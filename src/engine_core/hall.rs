//! Синхронизация от трамблера (`HALL_SYNC`) и управление накоплением
//! (`DWELL_CONTROL`).
//!
//! Модель повторяет `sources/hall.c` для варианта `HALL_SYNC + DWELL_CONTROL`:
//! датчик трамблера выдаёт N импульсов на 720° (N — число цилиндров), опорный
//! фронт задаётся `hall_flags.ckps_edge`, а искра отсчитывается от опорного
//! фронта на угол `degrees_btdc - advance`. Модуль только формирует логические
//! события `DwellStart`/`Spark`; регистры Timer1 и физические выходы здесь не
//! трогаются.
//!
//! # Соответствие C
//!
//! * `advance_angle = degrees_btdc - advance` — как `ckps_set_advance_angle()`.
//! * Если `advance_angle <= shutter_window_width` (или ширина окна равна 0),
//!   задержка считается от опорного фронта, иначе — от противоположного
//!   фронта на угол `advance_angle - shutter_window_width`. Это повторяет
//!   выбор `F_SELFRONT` в `ProcessFallingEdge()`.
//! * `hall_predict` включает предсказание периода по первой производной
//!   (`period = measured + (measured - previous)`), как в C.
//! * `CALIBRATION_DELAY = 2` и нижняя граница `15` тактов повторяют расчёт
//!   `OCR1A`.
//!
//! # Что упрощено
//!
//! В C накопление (`DWELL_CONTROL`) реализовано через COMPB предыдущего
//! цикла: `OCR1B = tmr + stroke_period - cr_acc_time`. В установившемся
//! режиме это эквивалентно «начать накопление за `dwell_ticks` до искры»,
//! что и моделируют события `DwellStart`/`Spark`. Счётчик переполнений
//! Timer1 (`t1oc`) здесь заменён проверкой переполнения задержки: если
//! задержка не помещается в 16 бит, декодер переходит в fail-safe.
//!
//! Стартовая искра от шторки (`F_SHUTTER`), окно детонации, запуск выборки
//! MAP, впрыск и стробоскоп в этот срез не входят — они не влияют на
//! расчёт угла и накопления и будут добавлены отдельными этапами.

use crate::timing::{ANGLE_MULTIPLIER, IgnitionAction};

/// Задержка входа в COMPA ISR, такты Timer1 (как `CALIBRATION_DELAY` в C).
const CALIBRATION_DELAY: u16 = 2;
/// Минимальная задержка до искры, такты Timer1 (как `15` в C).
const MIN_SPARK_DELAY: u16 = 15;
/// Максимальный предсказанный период, такты Timer1 (как `65500` в C).
const MAX_PREDICTED_PERIOD: u16 = 65_500;
/// Полный цикл 720° в единицах `ANGLE_MULTIPLIER`.
const FULL_CYCLE_ANGLE: i32 = 720 * ANGLE_MULTIPLIER as i32;

/// Фронт сигнала датчика трамблера.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HallEdge {
    /// Передний фронт (в C — `ICES1 = 0`).
    Falling,
    /// Задний фронт (в C — `ICES1 = 1`).
    Rising,
}

impl HallEdge {
    /// Фронт, на котором сработал захват при текущем `ICES1`.
    pub const fn from_rising_capture(rising: bool) -> Self {
        if rising { Self::Rising } else { Self::Falling }
    }

    /// Значение `ICES1` для следующего захвата: всегда противоположный фронт.
    pub const fn next_capture_rising(self) -> bool {
        matches!(self, Self::Falling)
    }
}

/// Ошибка конфигурации или расчёта трамблера.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HallError {
    /// Поддерживается от 1 до 8 цилиндров.
    UnsupportedCylinderCount,
    /// Ширина окна шторки должна быть меньше 720°.
    InvalidShutterWindow,
    /// Накопление не может быть нулевым.
    InvalidDwell,
    /// Угол опережения увёл расчёт в отрицательную задержку.
    NegativeAngle,
    /// Задержка не помещается в 16-битный счётчик Timer1.
    DelayOverflow,
    /// Мёртвое время или накопление не оставляют места до искры.
    DwellAfterSpark,
}

/// Параметры трамблера и управления накоплением.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HallConfig {
    /// Число цилиндров; для 4-зубого трамблера равно 4.
    pub cylinders: u8,
    /// Ширина окна шторки в единицах `ANGLE_MULTIPLIER`.
    pub shutter_window_width: u16,
    /// Угол от опорного фронта до ВМТ в единицах `ANGLE_MULTIPLIER`.
    pub degrees_btdc: i16,
    /// Опорный фронт датчика (`hall_flags.ckps_edge`).
    pub reference_edge: HallEdge,
    /// Накопление катушки в тактах Timer1 (`DWELL_CONTROL`).
    pub dwell_ticks: u16,
    /// Мёртвое время в тактах Timer1.
    pub dead_time_ticks: u16,
    /// Искра по заднему фронту импульса зажигания
    /// (`hall_flags.rising_spark`).
    pub rising_spark: bool,
    /// Предсказание периода по первой производной (`hall_predict`).
    pub predict_period: bool,
}

impl HallConfig {
    /// Создаёт и проверяет параметры трамблера.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        cylinders: u8,
        shutter_window_width: u16,
        degrees_btdc: i16,
        reference_edge: HallEdge,
        dwell_ticks: u16,
        dead_time_ticks: u16,
        rising_spark: bool,
        predict_period: bool,
    ) -> Result<Self, HallError> {
        if !(1..=8).contains(&cylinders) {
            return Err(HallError::UnsupportedCylinderCount);
        }
        if i32::from(shutter_window_width) >= FULL_CYCLE_ANGLE {
            return Err(HallError::InvalidShutterWindow);
        }
        if dwell_ticks == 0 {
            return Err(HallError::InvalidDwell);
        }
        Ok(Self {
            cylinders,
            shutter_window_width,
            degrees_btdc,
            reference_edge,
            dwell_ticks,
            dead_time_ticks,
            rising_spark,
            predict_period,
        })
    }

    /// Угол одного рабочего хода в единицах `ANGLE_MULTIPLIER`.
    pub const fn degrees_per_stroke(&self) -> i32 {
        FULL_CYCLE_ANGLE / self.cylinders as i32
    }

    /// Фронт импульса зажигания, на котором формируется искра.
    pub const fn spark_edge(&self) -> HallEdge {
        if self.rising_spark {
            HallEdge::Rising
        } else {
            HallEdge::Falling
        }
    }
}

/// Логическое событие для очереди Timer1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HallEvent {
    /// Задержка от текущего фронта в тактах Timer1.
    pub delay_ticks: u16,
    /// Что именно нужно сделать.
    pub action: IgnitionAction,
}

/// Результат обработки одного фронта.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HallOutput {
    /// На этом фронте измерен период хода (`F_STROKE`).
    pub stroke_event: bool,
    /// До двух событий: сначала `DwellStart`, затем `Spark`.
    pub events: [Option<HallEvent>; 2],
}

impl HallOutput {
    const fn empty() -> Self {
        Self {
            stroke_event: false,
            events: [None, None],
        }
    }
}

/// Состояние декодера трамблера.
pub struct HallState {
    config: HallConfig,
    stroke_period: u16,
    stroke_period_prev: u16,
    measure_start: u16,
    period_measured: bool,
    period_prediction_valid: bool,
    stroke_event_pending: bool,
    advance_angle: i16,
    pending_spark_delay: Option<u16>,
    error: bool,
}

impl HallState {
    /// Начальное состояние, как `ckps_init_state_variables()` в C.
    pub const fn new(config: HallConfig) -> Self {
        Self {
            config,
            stroke_period: 0xFFFF,
            stroke_period_prev: 0xFFFF,
            measure_start: 0,
            period_measured: false,
            period_prediction_valid: false,
            stroke_event_pending: false,
            advance_angle: config.degrees_btdc,
            pending_spark_delay: None,
            error: false,
        }
    }

    pub const fn config(&self) -> &HallConfig {
        &self.config
    }

    /// Период хода в тактах Timer1; `0xFFFF` до первого измерения.
    pub const fn stroke_period(&self) -> u16 {
        self.stroke_period
    }

    /// Признак измеренного периода.
    pub const fn has_period(&self) -> bool {
        self.period_measured
    }

    /// Признак рабочей синхронизации: период измерен и ошибки нет.
    ///
    /// После первого фронта период ещё не известен (`0xFFFF`), поэтому
    /// синхронизация появляется только со второго опорного фронта.
    pub const fn synchronized(&self) -> bool {
        self.period_measured && self.stroke_period != 0xFFFF && !self.error
    }

    /// Признак зафиксированной ошибки.
    pub const fn error(&self) -> bool {
        self.error
    }

    /// Угол от опорного фронта до искры в единицах `ANGLE_MULTIPLIER`.
    pub const fn advance_angle(&self) -> i16 {
        self.advance_angle
    }

    /// Устанавливает желаемый угол опережения, как `ckps_set_advance_angle()`.
    pub fn set_advance_angle(&mut self, angle: i16) {
        self.advance_angle = self.config.degrees_btdc.saturating_sub(angle);
    }

    /// Обновляет накопление без перезапуска декодера.
    pub fn set_dwell_ticks(&mut self, dwell_ticks: u16) {
        self.config.dwell_ticks = dwell_ticks;
    }

    /// Обновляет мёртвое время без перезапуска декодера.
    pub fn set_dead_time_ticks(&mut self, dead_time_ticks: u16) {
        self.config.dead_time_ticks = dead_time_ticks;
    }

    /// Обновляет ширину окна шторки.
    pub fn set_shutter_window_width(&mut self, width: u16) {
        self.config.shutter_window_width = width;
    }

    /// Забирает и сбрасывает признак синхронизации хода.
    pub fn take_stroke_event(&mut self) -> bool {
        let pending = self.stroke_event_pending;
        self.stroke_event_pending = false;
        pending
    }

    /// Полный сброс состояния, как `ckps_init_state_variables()`.
    pub fn reset(&mut self) {
        self.stroke_period = 0xFFFF;
        self.stroke_period_prev = 0xFFFF;
        self.measure_start = 0;
        self.period_measured = false;
        self.period_prediction_valid = false;
        self.stroke_event_pending = false;
        self.advance_angle = self.config.degrees_btdc;
        self.pending_spark_delay = None;
        self.error = false;
    }

    /// Обрабатывает фронт датчика трамблера.
    ///
    /// `timer_now` — значение Timer1 в момент фронта. Возвращает логические
    /// события, которые нужно поставить в очередь; физический вывод не
    /// переключается.
    pub fn on_edge(&mut self, timer_now: u16, edge: HallEdge) -> HallOutput {
        let mut output = HallOutput::empty();
        if self.error {
            return output;
        }

        if edge == self.config.reference_edge {
            self.process_reference_edge(timer_now, &mut output);
        } else {
            self.process_opposite_edge(&mut output);
        }
        output
    }

    fn process_reference_edge(&mut self, timer_now: u16, output: &mut HallOutput) {
        let measured = timer_now.wrapping_sub(self.measure_start);

        if self.period_measured {
            self.stroke_period = if self.config.predict_period && self.period_prediction_valid {
                let predicted = i32::from(measured) * 2 - i32::from(self.stroke_period_prev);
                predicted.clamp(0, i32::from(MAX_PREDICTED_PERIOD)) as u16
            } else {
                measured
            };
            self.stroke_period_prev = measured;
            self.period_prediction_valid = true;
            self.stroke_event_pending = true;
            output.stroke_event = true;

            let advance = i32::from(self.advance_angle);
            let window = i32::from(self.config.shutter_window_width);
            if advance <= window || window == 0 {
                // Искра внутри окна шторки или ширина окна неизвестна:
                // отсчитываем от опорного фронта.
                self.pending_spark_delay = None;
                self.schedule_spark(advance, output);
            } else {
                // Искра после окна: отсчитываем от противоположного фронта.
                match delay_for_angle(
                    advance - window,
                    self.stroke_period,
                    self.config.degrees_per_stroke(),
                ) {
                    Some(delay) => self.pending_spark_delay = Some(delay),
                    None => {
                        self.pending_spark_delay = None;
                        self.error = true;
                    }
                }
            }
        } else {
            // Первый фронт только запускает измерение, как `F_VHTPER` в C.
            self.period_measured = true;
            self.period_prediction_valid = false;
            self.stroke_event_pending = true;
            output.stroke_event = true;
        }

        self.measure_start = timer_now;
    }

    fn process_opposite_edge(&mut self, output: &mut HallOutput) {
        if let Some(delay) = self.pending_spark_delay.take() {
            self.schedule_spark_delay(delay, output);
        }
    }

    fn schedule_spark(&mut self, angle: i32, output: &mut HallOutput) {
        match delay_for_angle(angle, self.stroke_period, self.config.degrees_per_stroke()) {
            Some(delay) => self.schedule_spark_delay(delay, output),
            None => {
                self.error = true;
            }
        }
    }

    fn schedule_spark_delay(&mut self, spark_delay: u16, output: &mut HallOutput) {
        // Как `OCR1A = tmr + ((delay < 15) ? 15 : delay) - CALIBRATION_DELAY`.
        let spark_delay = spark_delay
            .max(MIN_SPARK_DELAY)
            .saturating_sub(CALIBRATION_DELAY);

        // DWELL_CONTROL: накопление начинается за `dwell_ticks` до искры.
        let dwell_start = i32::from(spark_delay) - i32::from(self.config.dwell_ticks);
        let dwell_start = if dwell_start < i32::from(self.config.dead_time_ticks) {
            self.config.dead_time_ticks
        } else {
            dwell_start as u16
        };

        if dwell_start >= spark_delay {
            // Мёртвое время или накопление не оставляют места до искры.
            self.error = true;
            return;
        }

        output.events[0] = Some(HallEvent {
            delay_ticks: dwell_start,
            action: IgnitionAction::DwellStart,
        });
        output.events[1] = Some(HallEvent {
            delay_ticks: spark_delay,
            action: IgnitionAction::Spark,
        });
    }
}

/// Переводит угол в единицах `ANGLE_MULTIPLIER` в такты Timer1.
fn delay_for_angle(angle_x16: i32, period_ticks: u16, degrees_per_stroke: i32) -> Option<u16> {
    if angle_x16 < 0 || degrees_per_stroke <= 0 {
        return None;
    }
    let numerator = (angle_x16 as u32).checked_mul(u32::from(period_ticks))?;
    let delay = numerator / degrees_per_stroke as u32;
    u16::try_from(delay).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> HallConfig {
        HallConfig::new(
            4,
            60 * ANGLE_MULTIPLIER as u16,
            60 * ANGLE_MULTIPLIER as i16,
            HallEdge::Falling,
            1_000,
            100,
            false,
            false,
        )
        .unwrap()
    }

    #[test]
    fn hall_geometry_matches_c_for_four_cylinders() {
        let state = HallState::new(config());
        assert_eq!(
            state.config().degrees_per_stroke(),
            180 * ANGLE_MULTIPLIER as i32
        );
        assert_eq!(state.advance_angle(), 60 * ANGLE_MULTIPLIER as i16);
    }

    #[test]
    fn edge_mapping_matches_ices1() {
        assert_eq!(HallEdge::from_rising_capture(false), HallEdge::Falling);
        assert_eq!(HallEdge::from_rising_capture(true), HallEdge::Rising);
        assert!(HallEdge::Falling.next_capture_rising());
        assert!(!HallEdge::Rising.next_capture_rising());
    }

    #[test]
    fn synchronization_appears_after_second_reference_edge() {
        let mut state = HallState::new(config());
        state.on_edge(0, HallEdge::Falling);
        assert!(!state.synchronized());

        state.on_edge(4_000, HallEdge::Falling);
        assert!(state.synchronized());
    }

    #[test]
    fn first_reference_edge_only_starts_measurement() {
        let mut state = HallState::new(config());
        let output = state.on_edge(1_000, HallEdge::Falling);
        assert!(output.stroke_event);
        assert_eq!(output.events, [None, None]);
        assert!(state.has_period());
        assert_eq!(state.stroke_period(), 0xFFFF);
    }

    #[test]
    fn second_reference_edge_schedules_dwell_and_spark() {
        let mut state = HallState::new(config());
        state.set_advance_angle(10 * ANGLE_MULTIPLIER as i16);
        state.on_edge(1_000, HallEdge::Falling);
        let output = state.on_edge(5_000, HallEdge::Falling);

        assert!(output.stroke_event);
        assert_eq!(state.stroke_period(), 4_000);

        let dwell = output.events[0].unwrap();
        let spark = output.events[1].unwrap();
        assert_eq!(dwell.action, IgnitionAction::DwellStart);
        assert_eq!(spark.action, IgnitionAction::Spark);
        // 50° из 180° при периоде 4000 тактов, минус калибровка 2.
        assert_eq!(spark.delay_ticks, 1_109);
        assert_eq!(dwell.delay_ticks, 109);
    }

    #[test]
    fn spark_inside_shutter_window_uses_reference_edge() {
        let mut state = HallState::new(config());
        // degrees_btdc = 60°, advance = 10° → advance_angle = 50° < window 60°.
        state.set_advance_angle(10 * ANGLE_MULTIPLIER as i16);
        state.on_edge(0, HallEdge::Falling);
        let output = state.on_edge(4_000, HallEdge::Falling);
        assert!(output.events[1].is_some());
    }

    #[test]
    fn spark_after_shutter_window_waits_for_opposite_edge() {
        let mut config = config();
        config.shutter_window_width = 20 * ANGLE_MULTIPLIER as u16;
        let mut state = HallState::new(config);
        state.set_advance_angle(10 * ANGLE_MULTIPLIER as i16);

        state.on_edge(0, HallEdge::Falling);
        let reference = state.on_edge(4_000, HallEdge::Falling);
        assert!(reference.stroke_event);
        assert_eq!(reference.events, [None, None]);

        let opposite = state.on_edge(4_500, HallEdge::Rising);
        let spark = opposite.events[1].unwrap();
        // (50° - 20°) из 180° при периоде 4000 тактов, минус калибровка 2.
        assert_eq!(spark.delay_ticks, 664);
    }

    #[test]
    fn dwell_respects_dead_time() {
        let mut config = config();
        config.dwell_ticks = 5_000;
        config.dead_time_ticks = 20;
        let mut state = HallState::new(config);
        state.set_advance_angle(10 * ANGLE_MULTIPLIER as i16);
        state.on_edge(0, HallEdge::Falling);
        let output = state.on_edge(4_000, HallEdge::Falling);

        let dwell = output.events[0].unwrap();
        assert_eq!(dwell.delay_ticks, 20);
        assert!(!state.error());
    }

    #[test]
    fn dwell_after_spark_is_rejected() {
        let mut config = config();
        config.dwell_ticks = 1_200;
        config.dead_time_ticks = 1_200;
        let mut state = HallState::new(config);
        state.set_advance_angle(10 * ANGLE_MULTIPLIER as i16);
        state.on_edge(0, HallEdge::Falling);
        let output = state.on_edge(4_000, HallEdge::Falling);

        assert_eq!(output.events, [None, None]);
        assert!(state.error());
    }

    #[test]
    fn prediction_uses_first_derivative() {
        let mut config = config();
        config.predict_period = true;
        let mut state = HallState::new(config);

        state.on_edge(0, HallEdge::Falling);
        state.on_edge(4_000, HallEdge::Falling);
        let output = state.on_edge(9_000, HallEdge::Falling);

        assert!(output.stroke_event);
        // 2 * 5000 - 4000 = 6000.
        assert_eq!(state.stroke_period(), 6_000);
    }

    #[test]
    fn six_cylinders_use_120_degree_strokes() {
        let config = HallConfig::new(
            6,
            0,
            60 * ANGLE_MULTIPLIER as i16,
            HallEdge::Falling,
            1_000,
            100,
            false,
            false,
        )
        .unwrap();
        let state = HallState::new(config);
        assert_eq!(
            state.config().degrees_per_stroke(),
            120 * ANGLE_MULTIPLIER as i32
        );
    }

    #[test]
    fn low_rpm_period_still_schedules_spark() {
        let mut state = HallState::new(config());
        state.set_advance_angle(10 * ANGLE_MULTIPLIER as i16);
        state.on_edge(0, HallEdge::Falling);
        // Почти полный 16-битный период — нижняя граница рабочего диапазона.
        let output = state.on_edge(65_000, HallEdge::Falling);

        assert!(!state.error());
        let spark = output.events[1].unwrap();
        let dwell = output.events[0].unwrap();
        // 50° из 180° при периоде 65000 тактов, минус калибровка 2.
        assert_eq!(spark.delay_ticks, 18_053);
        assert_eq!(dwell.delay_ticks, 17_053);
    }

    #[test]
    fn delay_overflow_sets_error() {
        let mut config = config();
        config.shutter_window_width = 0;
        config.degrees_btdc = 700 * ANGLE_MULTIPLIER as i16;
        let mut state = HallState::new(config);

        state.on_edge(0, HallEdge::Falling);
        let output = state.on_edge(65_000, HallEdge::Falling);

        assert_eq!(output.events, [None, None]);
        assert!(state.error());
    }

    #[test]
    fn negative_advance_angle_is_rejected() {
        let mut state = HallState::new(config());
        // Угол больше degrees_btdc даёт отрицательный advance_angle.
        state.set_advance_angle(70 * ANGLE_MULTIPLIER as i16);
        state.on_edge(0, HallEdge::Falling);
        let output = state.on_edge(4_000, HallEdge::Falling);

        assert_eq!(output.events, [None, None]);
        assert!(state.error());
    }

    #[test]
    fn reset_restores_initial_state() {
        let mut state = HallState::new(config());
        state.set_advance_angle(10 * ANGLE_MULTIPLIER as i16);
        state.on_edge(0, HallEdge::Falling);
        state.on_edge(4_000, HallEdge::Falling);

        state.reset();
        assert_eq!(state.stroke_period(), 0xFFFF);
        assert!(!state.has_period());
        assert!(!state.error());
        assert_eq!(state.advance_angle(), 60 * ANGLE_MULTIPLIER as i16);
        assert!(!state.take_stroke_event());
    }

    #[test]
    fn invalid_configuration_is_rejected() {
        assert_eq!(
            HallConfig::new(0, 0, 0, HallEdge::Falling, 1, 1, false, false),
            Err(HallError::UnsupportedCylinderCount)
        );
        assert_eq!(
            HallConfig::new(9, 0, 0, HallEdge::Falling, 1, 1, false, false),
            Err(HallError::UnsupportedCylinderCount)
        );
        assert_eq!(
            HallConfig::new(
                4,
                FULL_CYCLE_ANGLE as u16,
                0,
                HallEdge::Falling,
                1,
                1,
                false,
                false
            ),
            Err(HallError::InvalidShutterWindow)
        );
        assert_eq!(
            HallConfig::new(4, 0, 0, HallEdge::Falling, 0, 1, false, false),
            Err(HallError::InvalidDwell)
        );
    }

    #[test]
    fn spark_edge_follows_rising_spark_flag() {
        let mut config = config();
        assert_eq!(config.spark_edge(), HallEdge::Falling);
        config.rising_spark = true;
        assert_eq!(config.spark_edge(), HallEdge::Rising);
    }
}
