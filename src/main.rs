// SECU-3 Rust firmware entry point.

#![no_std]
#![no_main]
#![feature(abi_avr_interrupt)]

use panic_halt as _;

mod engine_core;
mod sensor_snapshot;
mod system_timer;
mod watchdog;

use engine_core::EngineCore;

#[unsafe(no_mangle)]
pub extern "C" fn main() -> ! {
    let dp = avr_device::atmega1284p::Peripherals::take()
        .expect("ATmega1284P peripherals must be available once");
    let _ = dp;

    watchdog::turn_off();
    system_timer::init();
    sensor_snapshot::init();
    engine_core::init_ckps_capture();
    watchdog::start_32ms();

    unsafe {
        avr_device::interrupt::enable();
    }

    let mut engine = EngineCore::new();
    engine.rotation_timeout.set(20);

    loop {
        watchdog::reset();
        let _ = engine.poll_cog_changed();

        if engine.rotation_stopped() {
            engine.engine_stopped();
        }

        let _sensors = sensor_snapshot::snapshot();
        let _ = engine.take_stroke_event();
    }
}