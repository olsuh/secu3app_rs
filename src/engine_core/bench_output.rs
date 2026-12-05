//! Общий стендовый выход PD4 для `bench_hall` и `bench_ckps`.
//!
//! Модуль компилируется только для AVR и только при одной из стендовых
//! возможностей. Он хранит единственный [`IgnitionOutput`] и применяет
//! сработавшие события прямо из COMPA ISR, поэтому длительность накопления
//! не зависит от главного цикла.
//!
//! Штатная прошивка этот модуль не содержит и PD4 не трогает.

use super::output::{IgnitionEnableConditions, IgnitionOutput, PortD4IgnitionPin};
use crate::timing::IgnitionAction;
use avr_device::interrupt::{Mutex, free};
use core::cell::RefCell;

static OUTPUT: Mutex<RefCell<Option<IgnitionOutput<PortD4IgnitionPin>>>> =
    Mutex::new(RefCell::new(None));

/// Создаёт драйвер PD4 и сразу выставляет неактивный уровень.
pub fn init(active_high: bool) {
    free(|cs| {
        *OUTPUT.borrow(cs).borrow_mut() =
            Some(IgnitionOutput::new(PortD4IgnitionPin::init(), active_high));
    });
}

/// Обновляет разрешение выхода по текущим условиям стенда.
pub fn update_enable(conditions: IgnitionEnableConditions) {
    free(|cs| {
        let output = OUTPUT.borrow(cs);
        if let Some(output) = output.borrow_mut().as_mut() {
            output.update_enable(conditions);
        }
    });
}

/// Применяет событие, сработавшее по Timer1 COMPA.
pub fn apply(action: IgnitionAction) {
    free(|cs| {
        let output = OUTPUT.borrow(cs);
        if let Some(output) = output.borrow_mut().as_mut() {
            output.apply(action);
        }
    });
}

/// Принудительно выключает PD4, сохраняя разрешение.
pub fn force_off() {
    free(|cs| {
        let output = OUTPUT.borrow(cs);
        if let Some(output) = output.borrow_mut().as_mut() {
            output.force_off();
        }
    });
}
