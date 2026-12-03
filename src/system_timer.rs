use avr_device::interrupt::{Mutex, free};
use core::cell::Cell;

const TIMER2_PRESCALER_128: u8 = 0x05;
const TIMER2_OVERFLOW_INTERRUPT: u8 = 1 << 0;

static SYSTEM_COUNTER: Mutex<Cell<u16>> = Mutex::new(Cell::new(0));

#[derive(Clone, Copy)]
pub struct TimerContext {
    pub start: u16,
    pub time: u16,
    pub fired: bool,
}

impl TimerContext {
    pub const fn stopped() -> Self {
        Self {
            start: 0,
            time: 0,
            fired: false,
        }
    }

    pub fn set(&mut self, ticks: u16) {
        self.start = system_counter();
        self.time = ticks;
        self.fired = false;
    }

    pub fn is_fired(&mut self) -> bool {
        if self.fired {
            return true;
        }

        let elapsed = system_counter().wrapping_sub(self.start);
        if elapsed > self.time {
            self.fired = true;
        }
        self.fired
    }
}

pub fn init() {
    unsafe {
        core::ptr::write_volatile(0xB0 as *mut u8, 0);
        core::ptr::write_volatile(0xB1 as *mut u8, TIMER2_PRESCALER_128);
        core::ptr::write_volatile(0xB2 as *mut u8, 0);
        core::ptr::write_volatile(0x70 as *mut u8, TIMER2_OVERFLOW_INTERRUPT);
    }
}

pub fn system_counter() -> u16 {
    free(|cs| SYSTEM_COUNTER.borrow(cs).get())
}

#[avr_device::interrupt(atmega1284p)]
fn TIMER2_OVF() {
    static DIVIDER: Mutex<Cell<u8>> = Mutex::new(Cell::new(5));

    free(|cs| {
        let divider = DIVIDER.borrow(cs);
        if divider.get() == 0 {
            divider.set(5);
            let counter = SYSTEM_COUNTER.borrow(cs);
            counter.set(counter.get().wrapping_add(1));
        } else {
            divider.set(divider.get() - 1);
        }
    });
}
