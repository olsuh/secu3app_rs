// SECU-3 Rust firmware entry point.

#![no_std]
#![no_main]
#![feature(abi_avr_interrupt)]

use panic_halt as _;

mod sensor_snapshot;
mod watchdog;

use secu3app_core::engine_core::{EngineCore, EngineMode, init_ckps_capture};

#[unsafe(no_mangle)]
pub extern "C" fn main() -> ! {
    #[cfg(feature = "ckps_startup_load")]
    let dp = avr_device::atmega1284p::Peripherals::take()
        .expect("ATmega1284P peripherals must be available once");
    #[cfg(not(feature = "ckps_startup_load"))]
    let _dp = avr_device::atmega1284p::Peripherals::take()
        .expect("ATmega1284P peripherals must be available once");
    #[cfg(feature = "ckps_startup_load")]
    let jumper = secu3app_core::jumper::init_default_eeprom_jumper(&dp.PORTC);

    watchdog::turn_off();
    secu3app_core::system_timer::init();
    sensor_snapshot::init();
    init_ckps_capture();
    watchdog::start_32ms();

    unsafe {
        avr_device::interrupt::enable();
    }

    let mut engine = EngineCore::new();
    #[cfg(feature = "ckps_startup_load")]
    engine.set_ckps_startup_status(jumper.status());
    engine.rotation_timeout.set(20);

    loop {
        watchdog::reset();
        let _ = engine.poll_cog_changed();
        let _ = engine.poll_timed_event();

        if engine.rotation_stopped() {
            engine.engine_stopped();
        }

        let sensors = sensor_snapshot::snapshot();
        engine.throttle_open = sensors.tps > 32;
        engine.update_state_machine();
        engine.ckps.set_advance_angle(0);
        engine.ckps.enable_ignition(
            !engine.capture_overflowed()
                && !engine.timed_event_overflowed()
                && (engine.mode != EngineMode::Start || sensors.voltage > 0),
        );
        let _ = engine.take_stroke_event();
        let _ = engine.ckps.take_stroke_event();
    }
}
