//! Драйвер одного логического выхода зажигания.
//!
//! Модуль отделяет алгоритм от физического вывода. Логика повторяет C:
//! `DwellStart` включает выход (накопление катушки), `Spark` выключает его,
//! а при любой ошибке или запрете выход принудительно переводится в
//! неактивное состояние. Сам по себе драйвер не включает зажигание: для
//! этого нужна явная политика [`IgnitionEnableConditions`].
//!
//! `DwellStart` подавляется, если выход запрещён; `Spark` и `force_off`
//! всегда дают неактивный уровень. Это соответствует требованию «выход
//! разрешён только при синхронизации и отсутствии ошибок».

use crate::timing::IgnitionAction;

/// Минимальный интерфейс физического вывода.
pub trait IgnitionPin {
    /// Устанавливает электрический уровень: `true` — высокий, `false` — низкий.
    fn set_level(&mut self, high: bool);
}

/// Условия, при которых выход зажигания разрешён.
///
/// Все поля должны быть безопасны одновременно. Любое из условий ошибки
/// или остановки запрещает выход, даже если синхронизация уже есть.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IgnitionEnableConditions {
    /// Декодер зафиксировал рабочий ход и синхронизацию.
    pub synchronized: bool,
    /// Ошибка декодера (например, отрицательный угол или переполнение).
    pub decoder_error: bool,
    /// Планировщик не смог поставить событие в очередь.
    pub schedule_failed: bool,
    /// Переполнение очереди захватов Timer1.
    pub capture_overflow: bool,
    /// Двигатель остановлен или истёк таймаут вращения.
    pub stopped: bool,
}

impl IgnitionEnableConditions {
    /// Выход разрешён только при синхронизации и отсутствии всех ошибок.
    pub const fn output_allowed(&self) -> bool {
        self.synchronized
            && !self.decoder_error
            && !self.schedule_failed
            && !self.capture_overflow
            && !self.stopped
    }
}

/// Драйвер одного выхода зажигания.
///
/// `active_high` задаёт электрический уровень активного состояния. Для
/// стенда по умолчанию используется высокий уровень на `DwellStart`.
pub struct IgnitionOutput<P: IgnitionPin> {
    pin: P,
    active_high: bool,
    enabled: bool,
    active: bool,
}

impl<P: IgnitionPin> IgnitionOutput<P> {
    /// Создаёт драйвер и сразу выставляет неактивный уровень.
    pub fn new(mut pin: P, active_high: bool) -> Self {
        pin.set_level(!active_high);
        Self {
            pin,
            active_high,
            enabled: false,
            active: false,
        }
    }

    /// Текущее логическое состояние выхода.
    pub const fn is_active(&self) -> bool {
        self.active
    }

    /// Признак разрешённого выхода.
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Разрешает или запрещает выход.
    ///
    /// Запрет немедленно переводит вывод в неактивное состояние. Разрешение
    /// не включает выход само по себе: нужно дождаться `DwellStart`.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.drive(false);
        }
    }

    /// Обновляет разрешение по полному набору условий.
    pub fn update_enable(&mut self, conditions: IgnitionEnableConditions) {
        self.set_enabled(conditions.output_allowed());
    }

    /// Применяет логическое событие.
    ///
    /// `DwellStart` активен только при разрешённом выходе. `Spark` и
    /// `InjectionStart` не включают выход; впрыск этим драйвером не
    /// управляется.
    pub fn apply(&mut self, action: IgnitionAction) {
        match action {
            IgnitionAction::DwellStart => {
                let active = self.enabled;
                self.drive(active);
            }
            IgnitionAction::Spark => self.drive(false),
            IgnitionAction::InjectionStart => {}
        }
    }

    /// Принудительно выключает выход, сохраняя текущее разрешение.
    pub fn force_off(&mut self) {
        self.drive(false);
    }

    fn drive(&mut self, active: bool) {
        self.active = active;
        let high = if active {
            self.active_high
        } else {
            !self.active_high
        };
        self.pin.set_level(high);
    }
}

#[cfg(target_arch = "avr")]
/// Выход зажигания на PD4 (SECU-3T `IGN_OUT1`).
///
/// PD4 настраивается как выход и сразу переводится в низкий уровень.
pub struct PortD4IgnitionPin;

#[cfg(target_arch = "avr")]
impl PortD4IgnitionPin {
    /// Настраивает PD4 как выход и выставляет низкий уровень.
    pub fn init() -> Self {
        let portd = unsafe { &*avr_device::atmega1284p::PORTD::ptr() };
        portd.ddrd().modify(|_, writer| writer.pd4().set_bit());
        let mut pin = Self;
        pin.set_level(false);
        pin
    }
}

#[cfg(target_arch = "avr")]
impl IgnitionPin for PortD4IgnitionPin {
    fn set_level(&mut self, high: bool) {
        let portd = unsafe { &*avr_device::atmega1284p::PORTD::ptr() };
        portd.portd().modify(|_, writer| {
            if high {
                writer.pd4().set_bit()
            } else {
                writer.pd4().clear_bit()
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct TestPin {
        high: bool,
        writes: usize,
    }

    impl IgnitionPin for TestPin {
        fn set_level(&mut self, high: bool) {
            self.high = high;
            self.writes += 1;
        }
    }

    #[test]
    fn constructor_leaves_output_inactive() {
        let output = IgnitionOutput::new(TestPin::default(), true);
        assert!(!output.is_active());
        assert!(!output.is_enabled());
    }

    #[test]
    fn dwell_is_suppressed_until_enabled() {
        let mut output = IgnitionOutput::new(TestPin::default(), true);
        output.apply(IgnitionAction::DwellStart);
        assert!(!output.is_active());
    }

    #[test]
    fn enabled_dwell_activates_and_spark_releases() {
        let mut output = IgnitionOutput::new(TestPin::default(), true);
        output.set_enabled(true);

        output.apply(IgnitionAction::DwellStart);
        assert!(output.is_active());

        output.apply(IgnitionAction::Spark);
        assert!(!output.is_active());
    }

    #[test]
    fn active_low_inverts_electrical_level() {
        let mut output = IgnitionOutput::new(TestPin::default(), false);
        output.set_enabled(true);
        output.apply(IgnitionAction::DwellStart);
        assert!(output.is_active());
        // Активный уровень при active_high = false — низкий.
        output.force_off();
        assert!(!output.is_active());
    }

    #[test]
    fn any_fault_disables_output() {
        let cases = [
            IgnitionEnableConditions {
                synchronized: false,
                ..IgnitionEnableConditions::default()
            },
            IgnitionEnableConditions {
                synchronized: true,
                decoder_error: true,
                ..IgnitionEnableConditions::default()
            },
            IgnitionEnableConditions {
                synchronized: true,
                schedule_failed: true,
                ..IgnitionEnableConditions::default()
            },
            IgnitionEnableConditions {
                synchronized: true,
                capture_overflow: true,
                ..IgnitionEnableConditions::default()
            },
            IgnitionEnableConditions {
                synchronized: true,
                stopped: true,
                ..IgnitionEnableConditions::default()
            },
        ];

        for conditions in cases {
            let mut output = IgnitionOutput::new(TestPin::default(), true);
            output.set_enabled(true);
            output.apply(IgnitionAction::DwellStart);
            assert!(output.is_active());

            output.update_enable(conditions);
            assert!(!output.is_active());
            assert!(!output.is_enabled());

            output.apply(IgnitionAction::DwellStart);
            assert!(!output.is_active());
        }
    }

    #[test]
    fn synchronized_conditions_enable_output() {
        let conditions = IgnitionEnableConditions {
            synchronized: true,
            ..IgnitionEnableConditions::default()
        };
        let mut output = IgnitionOutput::new(TestPin::default(), true);
        output.update_enable(conditions);
        assert!(output.is_enabled());

        output.apply(IgnitionAction::DwellStart);
        assert!(output.is_active());
    }

    #[test]
    fn injection_event_does_not_touch_ignition_output() {
        let mut output = IgnitionOutput::new(TestPin::default(), true);
        output.set_enabled(true);
        output.apply(IgnitionAction::InjectionStart);
        assert!(!output.is_active());
    }
}
