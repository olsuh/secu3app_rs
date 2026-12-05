//! Связка декодера трамблера `HALL_SYNC` с драйвером выхода зажигания.
//!
//! [`HallState`] рассчитывает задержки, а [`IgnitionOutput`] применяет
//! `DwellStart`/`Spark` к одному выводу. `HallIgnition` объединяет их и
//! добавляет правило безопасности: ошибка декодера немедленно выключает
//! выход и запрещает его до сброса.

use super::hall::{HallEdge, HallOutput, HallState};
use super::output::{IgnitionEnableConditions, IgnitionOutput, IgnitionPin};
use crate::timing::IgnitionAction;

/// Декодер трамблера вместе с одним выходом зажигания.
pub struct HallIgnition<P: IgnitionPin> {
    decoder: HallState,
    output: IgnitionOutput<P>,
}

impl<P: IgnitionPin> HallIgnition<P> {
    /// Создаёт связку и сразу выставляет неактивный уровень.
    pub fn new(decoder: HallState, pin: P, active_high: bool) -> Self {
        Self {
            decoder,
            output: IgnitionOutput::new(pin, active_high),
        }
    }

    pub const fn decoder(&self) -> &HallState {
        &self.decoder
    }

    pub fn decoder_mut(&mut self) -> &mut HallState {
        &mut self.decoder
    }

    pub const fn output(&self) -> &IgnitionOutput<P> {
        &self.output
    }

    /// Обновляет разрешение выхода с учётом текущей ошибки декодера.
    ///
    /// Внешние условия объединяются с `decoder.error()`: ошибка трамблера
    /// не может быть замаскирована вызывающей стороной.
    pub fn set_enabled(&mut self, conditions: IgnitionEnableConditions) {
        let conditions = IgnitionEnableConditions {
            decoder_error: conditions.decoder_error || self.decoder.error(),
            ..conditions
        };
        self.output.update_enable(conditions);
    }

    /// Обрабатывает фронт датчика и возвращает будущие события.
    ///
    /// При ошибке декодера выход немедленно выключается. Возвращённые
    /// события всё равно нужно поставить в очередь Timer1: они содержат
    /// задержки, а не готовые переключения.
    pub fn on_capture(&mut self, timer_now: u16, edge: HallEdge) -> HallOutput {
        let events = self.decoder.on_edge(timer_now, edge);
        if self.decoder.error() {
            self.output.force_off();
        }
        events
    }

    /// Применяет событие, сработавшее по таймеру.
    pub fn on_timer_event(&mut self, action: IgnitionAction) {
        self.output.apply(action);
    }

    /// Принудительно выключает выход.
    pub fn force_off(&mut self) {
        self.output.force_off();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timing::ANGLE_MULTIPLIER;

    #[derive(Default)]
    struct TestPin {
        high: bool,
    }

    impl IgnitionPin for TestPin {
        fn set_level(&mut self, high: bool) {
            self.high = high;
        }
    }

    fn config() -> super::super::hall::HallConfig {
        super::super::hall::HallConfig::new(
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

    fn synchronized() -> IgnitionEnableConditions {
        IgnitionEnableConditions {
            synchronized: true,
            ..IgnitionEnableConditions::default()
        }
    }

    #[test]
    fn hall_capture_drives_dwell_then_spark() {
        let decoder = HallState::new(config());
        let mut ignition = HallIgnition::new(decoder, TestPin::default(), true);
        ignition.set_enabled(synchronized());
        ignition
            .decoder_mut()
            .set_advance_angle(10 * ANGLE_MULTIPLIER as i16);

        ignition.on_capture(0, HallEdge::Falling);
        let events = ignition.on_capture(4_000, HallEdge::Falling);

        let dwell = events.events[0].unwrap();
        let spark = events.events[1].unwrap();
        assert_eq!(dwell.action, IgnitionAction::DwellStart);
        assert_eq!(spark.action, IgnitionAction::Spark);

        ignition.on_timer_event(dwell.action);
        assert!(ignition.output().is_active());
        ignition.on_timer_event(spark.action);
        assert!(!ignition.output().is_active());
    }

    #[test]
    fn decoder_error_forces_output_off_and_blocks_enable() {
        let decoder = HallState::new(config());
        let mut ignition = HallIgnition::new(decoder, TestPin::default(), true);
        ignition.set_enabled(synchronized());
        ignition
            .decoder_mut()
            .set_advance_angle(70 * ANGLE_MULTIPLIER as i16);

        ignition.on_capture(0, HallEdge::Falling);
        let _ = ignition.on_capture(4_000, HallEdge::Falling);

        assert!(ignition.decoder().error());
        assert!(!ignition.output().is_active());

        // Даже при synchronized = true ошибка декодера запрещает выход.
        ignition.set_enabled(synchronized());
        assert!(!ignition.output().is_enabled());
        ignition.on_timer_event(IgnitionAction::DwellStart);
        assert!(!ignition.output().is_active());
    }

    #[test]
    fn clocked_events_without_sync_stay_inactive() {
        let decoder = HallState::new(config());
        let mut ignition = HallIgnition::new(decoder, TestPin::default(), true);
        ignition
            .decoder_mut()
            .set_advance_angle(10 * ANGLE_MULTIPLIER as i16);

        ignition.on_capture(0, HallEdge::Falling);
        let events = ignition.on_capture(4_000, HallEdge::Falling);
        assert!(events.events[1].is_some());

        ignition.on_timer_event(IgnitionAction::DwellStart);
        assert!(!ignition.output().is_active());
    }

    #[test]
    fn stopping_releases_output() {
        let decoder = HallState::new(config());
        let mut ignition = HallIgnition::new(decoder, TestPin::default(), true);
        ignition.set_enabled(synchronized());
        ignition.on_timer_event(IgnitionAction::DwellStart);
        assert!(ignition.output().is_active());

        ignition.set_enabled(IgnitionEnableConditions {
            synchronized: true,
            stopped: true,
            ..IgnitionEnableConditions::default()
        });
        assert!(!ignition.output().is_active());
    }
}
