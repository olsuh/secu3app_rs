//! Стендовый отладочный UART: `DebugFrame` по USART0 (PD1/TXD).
//!
//! Модуль существует только при возможности `bench_debug_uart` и только на
//! AVR. Штатная прошивка его не содержит, USART0 не инициализирует и PD1 не
//! трогает.
//!
//! Передача не блокирует главный цикл: кадр копируется в небольшую очередь, а
//! байты выталкивает прерывание `USART0_UDRE`. Параметры линии — 115200 8N1 с
//! удвоением скорости (`U2X`), как в исходном `uart_init` для 20 МГц.

use super::debug_frame::DebugFrame;
use super::debug_transport::{DEBUG_TX_CAPACITY, DebugFrameQueue, DebugFrameScheduler};
use super::snapshot::EngineStateSnapshot;
use avr_device::interrupt::{Mutex, free};
use core::cell::RefCell;

/// `UBRR` для 115200 бод при 20 МГц и включённом `U2X`.
const UBRR_115200: u16 = 21;

const U2X0: u8 = 1 << 1;
const TXEN0: u8 = 1 << 3;
const UDRIE0: u8 = 1 << 5;
const UCSZ01: u8 = 1 << 2;
const UCSZ00: u8 = 1 << 1;

static QUEUE: Mutex<RefCell<DebugFrameQueue<DEBUG_TX_CAPACITY>>> =
    Mutex::new(RefCell::new(DebugFrameQueue::new()));
static SCHEDULER: Mutex<RefCell<DebugFrameScheduler>> =
    Mutex::new(RefCell::new(DebugFrameScheduler::new()));

fn usart() -> &'static avr_device::atmega1284p::usart0::RegisterBlock {
    unsafe { &*avr_device::atmega1284p::USART0::ptr() }
}

/// Настраивает USART0 на передачу и запускает расписание.
///
/// Вызывается до глобального включения прерываний. Приёмник не включается,
/// PD0 не используется.
pub fn init() {
    let usart = usart();
    usart
        .ubrr0()
        .write(|writer| unsafe { writer.ubrr0().bits(UBRR_115200) });
    usart.ucsr0a().write(|writer| unsafe { writer.bits(U2X0) });
    usart
        .ucsr0c()
        .write(|writer| unsafe { writer.bits(UCSZ01 | UCSZ00) });
    usart
        .ucsr0b()
        .write(|writer| unsafe { writer.bits(TXEN0 | UDRIE0) });

    free(|cs| {
        *QUEUE.borrow(cs).borrow_mut() = DebugFrameQueue::new();
        SCHEDULER
            .borrow(cs)
            .borrow_mut()
            .start(crate::system_timer::system_counter());
    });
}

/// Периодически кодирует снимок и ставит кадр в очередь передачи.
///
/// Вызывается из главного цикла. При переполнении очереди кадр пропускается
/// целиком, без частичной записи.
pub fn poll(snapshot: &EngineStateSnapshot) {
    let now = crate::system_timer::system_counter();
    let due = free(|cs| SCHEDULER.borrow(cs).borrow_mut().due(now));
    if !due {
        return;
    }

    let frame = DebugFrame::encode(snapshot);
    // Постановка кадра и разрешение прерывания — в одной критической секции.
    // Иначе ISR может опустошить очередь и выключить `UDRIE` между этими
    // действиями, и только что поставленный кадр ждал бы следующего периода.
    free(|cs| {
        if QUEUE.borrow(cs).borrow_mut().push_frame(frame.as_bytes()) {
            usart()
                .ucsr0b()
                .modify(|reader, writer| unsafe { writer.bits(reader.bits() | UDRIE0) });
        }
    });
}

#[avr_device::interrupt(atmega1284p)]
fn USART0_UDRE() {
    // Извлечение байта и выключение `UDRIE` при пустой очереди — атомарно
    // относительно `poll`, чтобы не потерять разрешение прерывания.
    free(|cs| {
        let byte = QUEUE.borrow(cs).borrow_mut().pop();
        match byte {
            Some(byte) => usart().udr0().write(|writer| unsafe { writer.bits(byte) }),
            None => usart()
                .ucsr0b()
                .modify(|reader, writer| unsafe { writer.bits(reader.bits() & !UDRIE0) }),
        }
    });
}
