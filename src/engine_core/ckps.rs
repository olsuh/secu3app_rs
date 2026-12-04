//! Декодер CKPS и планировщик событий зажигания/впрыска.

use crate::timing::{ANGLE_MULTIPLIER, IgnitionAction, WheelTiming};

use super::ignition::IgnitionScheduleConfig;
#[cfg(feature = "fuel_inject")]
use super::injection::{
    InjectionFuel, InjectionOperation, InjectionPulseReference, InjectionScheduleConfig,
    InjectionScheduleError,
};
use super::parameters::{CkpsParameterError, CkpsParameterSettings};

#[cfg(feature = "fuel_inject")]
const MAX_INJECTION_CHANNELS: usize = super::MAX_CKPS_CHANNELS as usize;

#[cfg(feature = "fuel_inject")]
const FULL_CYCLE_ANGLE: i32 = 720 * ANGLE_MULTIPLIER as i32;

#[cfg(feature = "fuel_inject")]
/// Число зубьев, на которое исходный алгоритм запрещает повторный захват канала.
const INJECTION_SKIP_TEETH_AFTER_PLAN: u8 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CkpsConfig {
    /// Число позиций зубьев на оборот, включая отсутствующие зубья.
    /// Для стандартного колеса 60-2 значение равно 60.
    pub wheel_teeth: u16,
    /// Число отсутствующих зубьев на колесе; для 60-2 равно 2.
    pub missing_teeth: u8,
    /// Число начальных захватов, используемых для стабилизации оценки периода.
    pub skip_teeth: u16,
    /// Порог обнаружения пропуска в формате Q8: 640 означает 2,5 периода.
    pub missing_threshold_factor: u16,
    /// Длительность импульса зажигания в зубах при режиме без DWELL_CONTROL.
    pub ignition_cogs: u8,
}

impl CkpsConfig {
    /// Возвращает параметры стандартного колеса 60-2 и начального пропуска 12 зубьев.
    pub const fn default_missing_two() -> Self {
        Self {
            wheel_teeth: 60,
            missing_teeth: 2,
            skip_teeth: 12,
            missing_threshold_factor: 640,
            ignition_cogs: 10,
        }
    }
}

/// Запрос на одновременное применение CKPS geometry и angular schedules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CkpsScheduleApplication {
    /// Проверенный набор геометрии и параметров импульсов.
    pub settings: CkpsParameterSettings,
    /// Длительность dwell в тактах Timer1 для всех ignition каналов.
    pub dwell_ticks: u16,
    /// Защитная задержка dwell в тактах Timer1.
    pub dead_time_ticks: u16,
    /// Канал зажигания, для которого строится typed schedule.
    pub ignition_channel: u8,
    /// Известный период зуба для привязки середины/конца впрыска.
    pub period_curr: u16,
    #[cfg(feature = "fuel_inject")]
    /// Вид топлива для выбора углов и конфигурации впрыска.
    pub fuel: InjectionFuel,
    #[cfg(feature = "fuel_inject")]
    /// Режим угла впрыска: прокрутка или рабочий цикл.
    pub operation: InjectionOperation,
    #[cfg(feature = "fuel_inject")]
    /// Текущая ширина впрыска в тактах Timer1.
    pub pulse_width_ticks: u16,
}

/// Ошибка атомарного применения CKPS geometry и schedule snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CkpsScheduleApplicationError {
    /// Ошибка геометрии или параметров CKPS.
    Parameter(CkpsParameterError),
    /// Ошибка построения/применения schedule впрыска.
    #[cfg(feature = "fuel_inject")]
    Injection(InjectionScheduleError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlannedTimerEvent {
    /// Временная метка обработанного зуба Timer1, от которой отсчитывается задержка.
    pub timer_now: u16,
    /// Задержка до события в тактах Timer1.
    pub delay_ticks: u16,
    /// Нулевой индекс логического канала события.
    pub channel: u8,
    /// Тип события; физический вывод этим планировщиком не переключается.
    pub action: IgnitionAction,
}

pub struct CkpsState {
    /// Геометрия колеса и параметры обнаружения опорного пропуска.
    pub config: CkpsConfig,
    /// Признак того, что опорный пропуск колеса уже распознан.
    pub synchronized: bool,
    /// Текущее состояние поиска синхронизации CKPS.
    pub starting_mode: u8,
    /// Номер зуба в цикле 720°, начиная с единицы после синхронизации.
    pub cog: u16,
    /// Номер зуба в пределах одного оборота коленвала.
    pub cog360: u16,
    /// Длительность последнего интервала между захватами, в тактах Timer1.
    pub period_curr: u16,
    /// Длительность предыдущего нормального интервала, в тактах Timer1.
    pub period_prev: u16,
    /// Предыдущее 16-битное значение регистра захвата ICR1.
    pub icr_prev: u16,
    /// Признак ожидающего события синхронизации рабочего цикла.
    pub stroke_event_pending: bool,
    /// Зафиксированная ошибка геометрии или положения опорного пропуска.
    pub error: bool,
    /// Остаток угла от фиксирующего зуба, в единицах `ANGLE_MULTIPLIER`.
    pub current_angle: u16,
    /// Зафиксированный угол опережения, в единицах `ANGLE_MULTIPLIER`.
    pub advance_angle: i16,
    advance_angle_buffered: i16,
    pub ignition_enabled: bool,
    pub(crate) ignition_schedule: Option<IgnitionScheduleConfig>,
    #[cfg(feature = "fuel_inject")]
    pub(crate) injection_schedule: Option<InjectionScheduleConfig>,
    /// Новые углы, которые будут применены при синхронизации расписания.
    #[cfg(feature = "fuel_inject")]
    pub(crate) injection_angles: [u16; MAX_INJECTION_CHANNELS],
    /// Согласованный снимок углов, используемый tooth-планировщиком.
    #[cfg(feature = "fuel_inject")]
    injection_angles_safe: [u16; MAX_INJECTION_CHANNELS],
    /// Защита от повторной постановки события в течение четырёх зубьев.
    #[cfg(feature = "fuel_inject")]
    pub(crate) injection_skip_teeth: [u8; MAX_INJECTION_CHANNELS],
    spark_pending: bool,
    dwell_pending: bool,
    dwell_blocked: bool,
    planned_events: [Option<PlannedTimerEvent>; 6],
    planned_head: usize,
    planned_tail: usize,
    planned_len: usize,
    schedule_failed: bool,
}

impl CkpsState {
    /// Создаёт начальное состояние декодера CKPS с заданной геометрией колеса.
    ///
    /// `config` задаёт число зубьев, пропуски и порог синхронизации.
    pub const fn new(config: CkpsConfig) -> Self {
        Self {
            config,
            synchronized: false,
            starting_mode: 0,
            cog: 0,
            cog360: 0,
            period_curr: 0,
            period_prev: 0,
            icr_prev: 0,
            stroke_event_pending: false,
            error: false,
            current_angle: 0,
            advance_angle: 0,
            advance_angle_buffered: 0,
            ignition_enabled: true,
            ignition_schedule: None,
            #[cfg(feature = "fuel_inject")]
            injection_schedule: None,
            #[cfg(feature = "fuel_inject")]
            injection_angles: [0; MAX_INJECTION_CHANNELS],
            #[cfg(feature = "fuel_inject")]
            injection_angles_safe: [0; MAX_INJECTION_CHANNELS],
            #[cfg(feature = "fuel_inject")]
            injection_skip_teeth: [0; MAX_INJECTION_CHANNELS],
            spark_pending: false,
            dwell_pending: false,
            dwell_blocked: false,
            planned_events: [None; 6],
            planned_head: 0,
            planned_tail: 0,
            planned_len: 0,
            schedule_failed: false,
        }
    }

    pub fn reset(&mut self) {
        self.synchronized = false;
        self.starting_mode = 0;
        self.cog = 0;
        self.cog360 = 0;
        self.period_curr = 0;
        self.period_prev = 0;
        self.stroke_event_pending = false;
        self.error = false;
        self.current_angle = 0;
        self.advance_angle = 0;
        self.advance_angle_buffered = 0;
        self.ignition_enabled = true;
        self.spark_pending = false;
        self.dwell_pending = false;
        self.dwell_blocked = false;
        self.planned_events = [None; 6];
        self.planned_head = 0;
        self.planned_tail = 0;
        self.planned_len = 0;
        self.schedule_failed = false;
        #[cfg(feature = "fuel_inject")]
        {
            self.injection_angles_safe = self.injection_angles;
            self.injection_skip_teeth = [0; MAX_INJECTION_CHANNELS];
        }
    }

    /// Атомарно применяет валидированный набор CKPS-настроек к декодеру.
    ///
    /// Сначала строится и проверяется `CkpsConfig`; только после успешной
    /// проверки заменяется текущее состояние и очищаются существующие
    /// ignition/injection расписания. Синхронизация и счётчики захвата сбрасываются,
    /// чтобы уже собранные зубья не смешались с новой геометрией.
    pub fn apply_parameter_settings(
        &mut self,
        settings: CkpsParameterSettings,
    ) -> Result<(), CkpsParameterError> {
        let config = settings.ckps_config()?;
        self.config = config;
        self.reset();
        self.ignition_schedule = None;
        #[cfg(feature = "fuel_inject")]
        {
            self.injection_schedule = None;
            self.injection_angles = [0; MAX_INJECTION_CHANNELS];
            self.injection_angles_safe = [0; MAX_INJECTION_CHANNELS];
            self.injection_skip_teeth = [0; MAX_INJECTION_CHANNELS];
        }
        Ok(())
    }

    /// Атомарно применяет CKPS geometry и один набор angular schedules.
    ///
    /// Все параметры и schedule-конструкции проверяются до mutation state.
    /// При injection Middle/End известный период зуба обязателен в запросе.
    pub fn apply_schedule_application(
        &mut self,
        request: CkpsScheduleApplication,
    ) -> Result<(), CkpsScheduleApplicationError> {
        let config = request
            .settings
            .ckps_config()
            .map_err(CkpsScheduleApplicationError::Parameter)?;
        let ignition_schedule = request
            .settings
            .ignition_schedule_for_channel(
                request.ignition_channel,
                request.dwell_ticks,
                request.dead_time_ticks,
            )
            .map_err(CkpsScheduleApplicationError::Parameter)?;

        #[cfg(feature = "fuel_inject")]
        let injection_schedule = {
            request
                .settings
                .injection_config(request.fuel)
                .map_err(CkpsScheduleApplicationError::Parameter)?;
            request
                .settings
                .injection_schedule(request.fuel, request.operation, request.pulse_width_ticks)
                .map_err(CkpsScheduleApplicationError::Parameter)?
        };

        self.config = config;
        self.reset();
        self.period_curr = request.period_curr;
        self.period_prev = request.period_curr;
        self.ignition_schedule = Some(ignition_schedule);
        self.spark_pending = false;
        self.dwell_pending = false;
        self.dwell_blocked = false;
        self.planned_events = [None; 6];
        self.planned_head = 0;
        self.planned_tail = 0;
        self.planned_len = 0;
        self.schedule_failed = false;

        #[cfg(feature = "fuel_inject")]
        {
            if let Err(error) = self.configure_injection_schedule(injection_schedule) {
                self.apply_parameter_settings(request.settings)
                    .map_err(CkpsScheduleApplicationError::Parameter)?;
                return Err(CkpsScheduleApplicationError::Injection(error));
            }
        }

        Ok(())
    }

    fn gap_detected(&self) -> bool {
        if self.config.missing_teeth == 0 {
            return false;
        }
        let barrier = (u32::from(self.period_prev)
            .saturating_mul(u32::from(self.config.missing_threshold_factor))
            >> 8) as u16;
        self.period_curr > barrier
    }

    /// Обрабатывает сохранённую временную метку входного захвата Timer1.
    ///
    /// `capture` — значение ICR1 в тактах Timer1, а не время вызова main-loop.
    /// Возвращает `true`, если захват обработан после синхронизации; `false`
    /// означает, что декодер ещё собирает интервалы для поиска опорного зуба
    /// либо обнаружил некорректную геометрию колеса.
    pub fn on_capture(&mut self, capture: u16) -> bool {
        if WheelTiming::new(self.config.wheel_teeth).is_none()
            || u16::from(self.config.missing_teeth) >= self.config.wheel_teeth
        {
            self.error = true;
            self.schedule_failed = true;
            return false;
        }

        self.period_curr = capture.wrapping_sub(self.icr_prev);
        self.icr_prev = capture;

        if !self.synchronized {
            if self.starting_mode == 0 {
                self.starting_mode = 1;
            }
            if self.cog >= self.config.skip_teeth {
                if self.config.missing_teeth == 0
                    || (self.config.missing_teeth != 0 && self.gap_detected())
                {
                    self.synchronized = true;
                    self.starting_mode = 2;
                    self.cog = 1;
                    self.cog360 = 1;
                    self.stroke_event_pending = true;
                    self.period_curr = self.period_prev;
                    self.dwell_pending = self.ignition_schedule.is_some();
                    self.dwell_blocked = self
                        .ignition_schedule
                        .is_some_and(|schedule| schedule.channel_count == 1);
                    #[cfg(feature = "fuel_inject")]
                    self.sync_injection_angles();
                    self.process_ckps_tooth(1, capture);
                    self.cog = 2;
                    self.cog360 = 2;
                    self.period_prev = self.period_curr;
                    return true;
                }
            }
            self.cog = self.cog.wrapping_add(1);
            self.period_prev = self.period_curr;
            return false;
        }

        let gap_detected = self.gap_detected();
        if gap_detected {
            let normal_period = self.period_prev;
            self.period_curr = normal_period;
            for missing_index in 0..self.config.missing_teeth {
                let periods_back = u16::from(self.config.missing_teeth - missing_index);
                let synthetic_capture =
                    capture.wrapping_sub(normal_period.wrapping_mul(periods_back));
                self.process_ckps_tooth(self.cog, synthetic_capture);
                self.cog = self.cog.wrapping_add(1);
                self.cog360 = self.cog360.wrapping_add(1);
            }

            if self.cog360 != self.config.wheel_teeth.saturating_add(1) {
                self.error = true;
            }
            self.cog360 = 1;
            let total_cogs = self.config.wheel_teeth.saturating_mul(2);
            if self.cog == total_cogs.saturating_add(1) {
                self.cog = 1;
            }
            self.stroke_event_pending = true;
        }

        let processed_cog = self.cog;
        self.process_ckps_tooth(processed_cog, capture);
        self.cog = self.cog.wrapping_add(1);
        self.cog360 = self.cog360.wrapping_add(1);
        if self.config.missing_teeth == 0 && self.cog360 >= self.config.wheel_teeth {
            self.cog360 = 1;
            self.stroke_event_pending = true;
        }
        self.period_prev = self.period_curr;
        true
    }

    /// Обрабатывает штатный или восстановленный зуб и планирует события.
    ///
    /// `cog` — номер текущего зуба в цикле 720°; `timer_now` — временная метка
    /// этого зуба в Timer1, включая оценённое время восстановленного зуба.
    fn process_ckps_tooth(&mut self, cog: u16, timer_now: u16) {
        if self.schedule_failed {
            return;
        }
        let Some(wheel_timing) = WheelTiming::new(self.config.wheel_teeth) else {
            self.schedule_failed = true;
            return;
        };

        let degrees_per_cog = wheel_timing.degrees_per_tooth();
        if let Some(schedule) = self.ignition_schedule {
            const LATCH_ANGLE: u32 = 66 * ANGLE_MULTIPLIER;
            let latch_cogs =
                (LATCH_ANGLE + u32::from(degrees_per_cog) - 1) / u32::from(degrees_per_cog);
            let start_angle = (latch_cogs * u32::from(degrees_per_cog)) as u16;
            let total_cogs = i32::from(self.config.wheel_teeth) * 2;
            let latch_cog =
                (i32::from(schedule.tdc_cog) - latch_cogs as i32).rem_euclid(total_cogs);
            let latch_cog = if latch_cog == 0 {
                total_cogs as u16
            } else {
                latch_cog as u16
            };

            if cog == latch_cog {
                self.current_angle = start_angle;
                self.advance_angle = self.advance_angle_buffered;
                self.spark_pending = true;
            }

            let teeth_to_tdc =
                (i32::from(schedule.tdc_cog) - i32::from(cog)).rem_euclid(total_cogs);
            let teeth_to_tdc = if teeth_to_tdc == 0 {
                total_cogs
            } else {
                teeth_to_tdc
            };
            let angle_to_spark =
                teeth_to_tdc * i32::from(degrees_per_cog) - i32::from(self.advance_angle);

            if self.dwell_blocked && angle_to_spark > LATCH_ANGLE as i32 {
                self.dwell_blocked = false;
            }
            if self.dwell_pending && !self.dwell_blocked {
                if let Some(delay_ticks) = wheel_timing.dwell_delay(
                    angle_to_spark,
                    self.period_curr,
                    schedule.dwell_ticks,
                    schedule.dead_time_ticks,
                ) {
                    self.push_planned_event(PlannedTimerEvent {
                        timer_now,
                        channel: schedule.channel,
                        delay_ticks,
                        action: IgnitionAction::DwellStart,
                    });
                    self.dwell_pending = false;
                }
            }

            if self.spark_pending {
                let spark_diff = self.current_angle.wrapping_sub(self.advance_angle as u16);
                if spark_diff <= degrees_per_cog.saturating_mul(2) {
                    if let Some(delay_ticks) =
                        wheel_timing.spark_delay(spark_diff, self.period_curr)
                    {
                        self.push_planned_event(PlannedTimerEvent {
                            timer_now,
                            delay_ticks,
                            channel: schedule.channel,
                            action: IgnitionAction::Spark,
                        });
                        self.spark_pending = false;
                        self.dwell_pending = true;
                    } else {
                        self.schedule_failed = true;
                        self.spark_pending = false;
                    }
                }
            }

            self.current_angle = self.current_angle.wrapping_sub(degrees_per_cog);
        }

        #[cfg(feature = "fuel_inject")]
        self.process_injection_tooth(cog, timer_now, wheel_timing);
    }

    #[cfg(feature = "fuel_inject")]
    /// Проверяет один зуб для каждого канала и при необходимости ставит COMPB-событие.
    ///
    /// `cog` — номер зуба в цикле 720°; `timer_now` — временная метка его захвата;
    /// `timing` содержит фиксированную геометрию колеса и обратный коэффициент.
    fn process_injection_tooth(&mut self, cog: u16, timer_now: u16, timing: WheelTiming) {
        let Some(schedule) = self.injection_schedule else {
            return;
        };
        let degrees_per_cog = timing.degrees_per_tooth();

        for channel in 0..usize::from(schedule.channel_count) {
            if self.injection_skip_teeth[channel] != 0 {
                self.injection_skip_teeth[channel] -= 1;
                continue;
            }

            let angle_at_tooth = i32::from(cog) * i32::from(degrees_per_cog);
            let angle_to_injection = (i32::from(self.injection_angles_safe[channel])
                - angle_at_tooth)
                .rem_euclid(FULL_CYCLE_ANGLE) as u16;
            if angle_to_injection > degrees_per_cog.saturating_mul(2) {
                continue;
            }

            let Some(delay_ticks) = timing.injection_delay(angle_to_injection, self.period_curr)
            else {
                self.mark_schedule_failed();
                return;
            };
            self.push_planned_event(PlannedTimerEvent {
                timer_now,
                delay_ticks,
                channel: channel as u8,
                action: IgnitionAction::InjectionStart,
            });
            if self.schedule_failed {
                return;
            }

            self.sync_injection_angles();
            self.injection_skip_teeth[channel] = INJECTION_SKIP_TEETH_AFTER_PLAN;
        }
    }

    #[cfg(feature = "fuel_inject")]
    fn sync_injection_angles(&mut self) {
        let Some(schedule) = self.injection_schedule else {
            return;
        };
        for channel in 0..usize::from(schedule.channel_count) {
            self.injection_angles_safe[channel] = self.injection_angles[channel];
        }
    }

    fn push_planned_event(&mut self, event: PlannedTimerEvent) {
        if self.schedule_failed {
            return;
        }
        if self.planned_len == self.planned_events.len() {
            self.mark_schedule_failed();
            return;
        }
        self.planned_events[self.planned_head] = Some(event);
        self.planned_head = (self.planned_head + 1) % self.planned_events.len();
        self.planned_len += 1;
    }

    pub fn take_stroke_event(&mut self) -> bool {
        core::mem::replace(&mut self.stroke_event_pending, false)
    }

    /// Сохраняет угол опережения для фиксации на следующем фиксирующем зубе.
    ///
    /// `angle` измеряется в единицах `ANGLE_MULTIPLIER` (32 единицы на градус).
    pub fn set_advance_angle(&mut self, angle: i16) {
        self.advance_angle_buffered = angle;
    }

    pub fn enable_ignition(&mut self, enabled: bool) {
        self.ignition_enabled = enabled;
    }

    /// Проверяет и включает планирование накопления катушки и искры без управления выводами.
    ///
    /// `schedule.tdc_cog` и `schedule.channel` задают точку ВМТ и логический
    /// канал; длительность накопления и защитная задержка задаются в тактах Timer1. Возвращает
    /// `false`, если номер зуба или канал не входят в допустимые границы.
    pub fn configure_ignition_schedule(&mut self, schedule: IgnitionScheduleConfig) -> bool {
        let total_cogs = self.config.wheel_teeth.saturating_mul(2);
        if schedule.tdc_cog == 0
            || schedule.tdc_cog > total_cogs
            || schedule.channel_count == 0
            || schedule.channel >= schedule.channel_count
        {
            return false;
        }

        self.ignition_schedule = Some(schedule);
        self.spark_pending = false;
        self.dwell_pending = false;
        self.dwell_blocked = false;
        self.planned_events = [None; 6];
        self.planned_head = 0;
        self.planned_tail = 0;
        self.planned_len = 0;
        self.schedule_failed = false;
        true
    }

    /// Настраивает углы начала впрыска для планировщика COMPB.
    ///
    /// `phase` — угол до ВМТ, умноженный на 32; `pulse_width_ticks` — длительность
    /// импульса в тактах Timer1; `base_tdc_cog` — зуб ВМТ первого канала в
    /// цикле 720°; `channel_count` — число каналов (от 1 до 8). Для режимов
    /// `Middle` и `End` нужен измеренный период зуба, чтобы перевести ширину
    /// импульса из времени в угол.
    #[cfg(feature = "fuel_inject")]
    pub fn configure_injection_schedule(
        &mut self,
        schedule: InjectionScheduleConfig,
    ) -> Result<(), InjectionScheduleError> {
        let total_cogs = self.config.wheel_teeth.saturating_mul(2);
        if schedule.base_tdc_cog == 0 || schedule.base_tdc_cog > total_cogs {
            return Err(InjectionScheduleError::InvalidBaseTdcCog);
        }
        if schedule.channel_count == 0
            || usize::from(schedule.channel_count) > MAX_INJECTION_CHANNELS
        {
            return Err(InjectionScheduleError::InvalidChannelCount);
        }

        let timing = WheelTiming::new(self.config.wheel_teeth)
            .ok_or(InjectionScheduleError::InvalidWheelGeometry)?;
        let mut phase = FULL_CYCLE_ANGLE - i32::from(schedule.phase);
        if schedule.pulse_reference != InjectionPulseReference::Begin {
            if self.period_curr == 0 {
                return Err(InjectionScheduleError::PeriodUnavailable);
            }
            let pulse_angle = (u32::from(schedule.pulse_width_ticks)
                * u32::from(timing.degrees_per_tooth())
                / u32::from(self.period_curr)) as i32;
            phase -= match schedule.pulse_reference {
                InjectionPulseReference::Begin => 0,
                InjectionPulseReference::Middle => pulse_angle >> 1,
                InjectionPulseReference::End => pulse_angle,
            };
        }
        let phase = phase.rem_euclid(FULL_CYCLE_ANGLE);
        // Сохраняем Q8-порядок C: дробная часть числа зубьев отбрасывается
        // только после умножения индекса канала на шаг между каналами.
        let cogs_per_channel_q8 = (u32::from(total_cogs) << 8) / u32::from(schedule.channel_count);

        self.injection_angles = [0; MAX_INJECTION_CHANNELS];
        for channel in 0..u32::from(schedule.channel_count) {
            let channel_offset = ((channel * cogs_per_channel_q8) >> 8) as i32;
            let tdc_cog = timing.normalize_tooth(i32::from(schedule.base_tdc_cog) + channel_offset);
            let angle = (i32::from(tdc_cog) * i32::from(timing.degrees_per_tooth()) + phase)
                .rem_euclid(FULL_CYCLE_ANGLE);
            self.injection_angles[channel as usize] = angle as u16;
        }
        self.injection_schedule = Some(schedule);
        if !self.synchronized {
            self.sync_injection_angles();
        }
        Ok(())
    }

    pub fn take_planned_timer_event(&mut self) -> Option<PlannedTimerEvent> {
        if self.planned_len == 0 {
            return None;
        }

        let event = self.planned_events[self.planned_tail].take();
        self.planned_tail = (self.planned_tail + 1) % self.planned_events.len();
        self.planned_len -= 1;
        event
    }

    pub const fn schedule_failed(&self) -> bool {
        self.schedule_failed
    }

    pub(crate) fn mark_schedule_failed(&mut self) {
        self.schedule_failed = true;
        self.planned_events = [None; 6];
        self.planned_head = 0;
        self.planned_tail = 0;
        self.planned_len = 0;
    }
}
