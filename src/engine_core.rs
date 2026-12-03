use crate::system_timer::TimerContext;
use avr_device::interrupt::{free, Mutex};
use core::cell::Cell;

static COG_EVENTS: Mutex<Cell<u16>> = Mutex::new(Cell::new(0));

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EngineMode {
    Start,
    Idle,
    Work,
}

pub struct EngineCore {
    pub mode: EngineMode,
    pub cog: u16,
    pub cog360: u8,
    pub stroke_event_pending: bool,
    pub rotation_timeout: TimerContext,
}

impl EngineCore {
    pub const fn new() -> Self {
        Self {
            mode: EngineMode::Start,
            cog: 0,
            cog360: 0,
            stroke_event_pending: false,
            rotation_timeout: TimerContext::stopped(),
        }
    }

    pub fn cog_changed(&mut self) {
        self.cog = self.cog.wrapping_add(1);
        self.cog360 = self.cog360.wrapping_add(1);
        self.stroke_event_pending = self.cog360 >= 1;
        self.rotation_timeout.set(20);
    }

    pub fn take_stroke_event(&mut self) -> bool {
        core::mem::replace(&mut self.stroke_event_pending, false)
    }

    pub fn rotation_stopped(&mut self) -> bool {
        self.rotation_timeout.is_fired()
    }

    pub fn engine_stopped(&mut self) {
        self.mode = EngineMode::Start;
        self.cog = 0;
        self.cog360 = 0;
        self.rotation_timeout.set(20);
    }

    pub fn poll_cog_changed(&mut self) -> bool {
        let pending = free(|cs| {
            let events = COG_EVENTS.borrow(cs);
            let pending = events.get();
            if pending != 0 {
                events.set(pending - 1);
            }
            pending != 0
        });
        if pending {
            self.cog_changed();
        }
        pending
    }
}

pub fn init_ckps_capture() {
    unsafe {
        core::ptr::write_volatile(0x81 as *mut u8, (1 << 6) | 1);
        core::ptr::write_volatile(0x6F as *mut u8, 1 << 5);
    }
}

#[avr_device::interrupt(atmega1284p)]
fn TIMER1_CAPT() {
    free(|cs| {
        let events = COG_EVENTS.borrow(cs);
        events.set(events.get().wrapping_add(1));
    });
}
