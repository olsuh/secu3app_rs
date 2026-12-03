use avr_device::interrupt::{free, Mutex};
use core::cell::Cell;

#[derive(Clone, Copy, Default)]
pub struct SensorSnapshot {
    pub map: u16,
    pub voltage: u16,
    pub coolant: u16,
    pub tps: u16,
    pub add_i1: u16,
    pub add_i2: u16,
    pub knock: u16,
}

static SNAPSHOT: Mutex<Cell<SensorSnapshot>> =
    Mutex::new(Cell::new(SensorSnapshot {
        map: 0,
        voltage: 0,
        coolant: 0,
        tps: 0,
        add_i1: 0,
        add_i2: 0,
        knock: 0,
    }));

const ADC_CHANNELS: [u8; 7] = [2, 1, 0, 7, 6, 5, 3];

pub fn init() {
    unsafe {
        core::ptr::write_volatile(0x7C as *mut u8, 0);
        core::ptr::write_volatile(0x7A as *mut u8, 1 << 7 | 1 << 6);
        core::ptr::write_volatile(0x7B as *mut u8, 0);
        start_channel(ADC_CHANNELS[0]);
    }
}

pub fn snapshot() -> SensorSnapshot {
    free(|cs| SNAPSHOT.borrow(cs).get())
}

fn start_channel(channel: u8) {
    unsafe {
        core::ptr::write_volatile(0x7C as *mut u8, channel & 0x07);
        core::ptr::write_volatile(
            0x7A as *mut u8,
            (1 << 7) | (1 << 6) | (1 << 3) | 0x07,
        );
    }
}

#[avr_device::interrupt(atmega1284p)]
fn ADC() {
    static CHANNEL_INDEX: Mutex<Cell<usize>> = Mutex::new(Cell::new(0));

    unsafe {
        let value = core::ptr::read_volatile(0x78 as *const u16);
        free(|cs| {
            let index = CHANNEL_INDEX.borrow(cs);
            let current = index.get();
            let snapshot = SNAPSHOT.borrow(cs);
            let mut next = snapshot.get();

            match ADC_CHANNELS[current] {
                2 => next.map = value,
                1 => next.voltage = value,
                0 => next.coolant = value,
                7 => next.tps = value,
                6 => next.add_i1 = value,
                5 => next.add_i2 = value,
                3 => next.knock = value,
                _ => {}
            }
            snapshot.set(next);

            let following = (current + 1) % ADC_CHANNELS.len();
            index.set(following);
            start_channel(ADC_CHANNELS[following]);
        });
    }
}
