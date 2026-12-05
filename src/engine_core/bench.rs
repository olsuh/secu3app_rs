//! Стендовая активация `HALL_SYNC` на AVR: захват Timer1 и выход PD4.
//!
//! Модуль существует только при возможности `bench_hall` (она включает
//! `hall_sync`). Обычная прошивка его не содержит и не трогает PD4.
//!
//! Захват повторяет `sources/hall.c`: `ICES1` переключается на каждом
//! фронте, `HallState::on_edge` считает задержки, а `DwellStart`/`Spark`
//! ставятся в очередь COMPA. Сработавшее событие применяется к PD4 прямо
//! в COMPA ISR, поэтому дрожание не зависит от главного цикла.
//!
//! Выход разрешён только при измеренном периоде, отсутствии ошибки
//! декодера, отсутствии переполнения очереди и вращении вала. При остановке
//! или ошибке PD4 принудительно переводится в неактивный уровень.

use super::hall::{HallConfig, HallEdge, HallState};
use super::output::{IgnitionEnableConditions, IgnitionOutput, PortD4IgnitionPin};
use crate::timing::IgnitionAction;
use avr_device::interrupt::{Mutex, free};
use core::cell::{Cell, RefCell};

static HALL: Mutex<RefCell<Option<HallState>>> = Mutex::new(RefCell::new(None));
static OUTPUT: Mutex<RefCell<Option<IgnitionOutput<PortD4IgnitionPin>>>> =
    Mutex::new(RefCell::new(None));
static STROKE: Mutex<Cell<bool>> = Mutex::new(Cell::new(false));
static SCHEDULE_FAILED: Mutex<Cell<bool>> = Mutex::new(Cell::new(false));

fn timer1() -> &'static avr_device::atmega1284p::tc1::RegisterBlock {
    unsafe { &*avr_device::atmega1284p::TC1::ptr() }
}

/// Инициализирует декодер, PD4 и захват Timer1.
///
/// Вызывается до глобального включения прерываний. `active_high = true`
/// означает, что `DwellStart` даёт высокий уровень на PD4.
pub fn init(config: HallConfig, active_high: bool) {
    let reference_edge = config.reference_edge;
    free(|cs| {
        *HALL.borrow(cs).borrow_mut() = Some(HallState::new(config));
        *OUTPUT.borrow(cs).borrow_mut() =
            Some(IgnitionOutput::new(PortD4IgnitionPin::init(), active_high));
        STROKE.borrow(cs).set(false);
        SCHEDULE_FAILED.borrow(cs).set(false);
    });
    configure_capture(reference_edge);
}

fn configure_capture(reference_edge: HallEdge) {
    const ICNC1: u8 = 1 << 7;
    const ICES1: u8 = 1 << 6;
    const CS11: u8 = 1 << 1;
    const CS10: u8 = 1;
    const ICIE1: u8 = 1 << 5;
    const ICF1: u8 = 1 << 5;

    timer1().tccr1a().write(|writer| unsafe { writer.bits(0) });
    // Первый захват — по опорному фронту, как `F_SELEDGE` в C.
    let capture_bits = match reference_edge {
        HallEdge::Falling => ICNC1 | CS11 | CS10,
        HallEdge::Rising => ICNC1 | ICES1 | CS11 | CS10,
    };
    timer1()
        .tccr1b()
        .write(|writer| unsafe { writer.bits(capture_bits) });
    timer1()
        .tifr1()
        .write(|writer| unsafe { writer.bits(ICF1) });
    timer1()
        .timsk1()
        .modify(|reader, writer| unsafe { writer.bits(reader.bits() | ICIE1) });
}

fn handle_capture() {
    let capture = timer1().icr1().read().bits();
    let rising = timer1().tccr1b().read().ices1().bit_is_set();
    timer1().tccr1b().modify(|_, writer| {
        if rising {
            writer.ices1().clear_bit()
        } else {
            writer.ices1().set_bit()
        }
    });
    let edge = HallEdge::from_rising_capture(rising);

    let (output, decoder_error) = free(|cs| {
        let mut hall = HALL.borrow(cs).borrow_mut();
        match hall.as_mut() {
            Some(state) => {
                let output = state.on_edge(capture, edge);
                (Some(output), state.error())
            }
            None => (None, true),
        }
    });
    free(|cs| STROKE.borrow(cs).set(true));

    if decoder_error {
        // Ошибка декодера: не ставим новые события и убираем уже
        // запланированные, чтобы запоздавший `DwellStart` не поднял PD4.
        force_off();
        return;
    }
    let Some(output) = output else {
        return;
    };
    for event in output.events.iter().flatten() {
        let result = crate::timing::enqueue_ignition(capture, event.delay_ticks, 0, event.action);
        if result.is_err() {
            free(|cs| SCHEDULE_FAILED.borrow(cs).set(true));
            force_off();
            return;
        }
    }
}

/// Забирает и сбрасывает признак нового фронта вала.
pub fn take_stroke() -> bool {
    free(|cs| {
        let stroke = STROKE.borrow(cs);
        let pending = stroke.get();
        stroke.set(false);
        pending
    })
}

/// Обновляет разрешение выхода по состоянию декодера и остановке.
///
/// Вызывается из главного цикла; доступ к статикам защищён `free`.
pub fn update_enable(stopped: bool) {
    free(|cs| {
        let hall_cell = HALL.borrow(cs);
        let hall = hall_cell.borrow();
        let synchronized = hall.as_ref().map_or(false, HallState::synchronized);
        let decoder_error = hall.as_ref().map_or(true, HallState::error);
        let conditions = IgnitionEnableConditions {
            synchronized,
            decoder_error,
            schedule_failed: SCHEDULE_FAILED.borrow(cs).get(),
            capture_overflow: false,
            stopped,
        };

        let output_cell = OUTPUT.borrow(cs);
        if let Some(output) = output_cell.borrow_mut().as_mut() {
            output.update_enable(conditions);
        }
    });
}

/// Применяет сработавшее событие к PD4. Вызывается из COMPA ISR.
pub fn apply(action: IgnitionAction) {
    free(|cs| {
        let output_cell = OUTPUT.borrow(cs);
        if let Some(output) = output_cell.borrow_mut().as_mut() {
            output.apply(action);
        }
    });
}

/// Принудительно выключает PD4 и снимает запланированные события.
///
/// Очистка очереди важна при остановке и ошибке: иначе событие, попавшее в
/// очередь до отказа, может поднять PD4 уже после `force_off`.
pub fn force_off() {
    crate::timing::clear_scheduled();
    free(|cs| {
        let output_cell = OUTPUT.borrow(cs);
        if let Some(output) = output_cell.borrow_mut().as_mut() {
            output.force_off();
        }
    });
}

#[avr_device::interrupt(atmega1284p)]
fn TIMER1_CAPT() {
    handle_capture();
}
