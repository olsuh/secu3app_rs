// SECU-3 Rust firmware entry point.

#![no_std]
#![no_main]
#![feature(abi_avr_interrupt)]

use panic_halt as _;

mod sensor_snapshot;
mod watchdog;

#[cfg(not(feature = "bench_hall"))]
use secu3app_core::engine_core::init_ckps_capture;
use secu3app_core::engine_core::{EngineCore, EngineMode};
#[cfg(feature = "bench_hall")]
use secu3app_core::engine_core::{HallConfig, HallEdge, bench};
#[cfg(feature = "bench_hall")]
use secu3app_core::timing::ANGLE_MULTIPLIER;

#[unsafe(no_mangle)]
pub extern "C" fn main() -> ! {
    let dp = avr_device::atmega1284p::Peripherals::take()
        .expect("ATmega1284P peripherals must be available once");
    #[cfg(feature = "ckps_startup_load")]
    let jumper = secu3app_core::jumper::init_default_eeprom_jumper(&dp.PORTC);

    watchdog::turn_off();
    secu3app_core::system_timer::init();
    sensor_snapshot::init(&dp.ADC);
    #[cfg(not(feature = "bench_hall"))]
    init_ckps_capture();
    #[cfg(feature = "bench_hall")]
    {
        // Стендовый конфиг 4-цилиндрового трамблера, а не калибровка
        // двигателя: окно шторки неизвестно (0), 60° BTDC, накопление
        // около 3 мс и dead time около 0,5 мс при такте Timer1 3,2 мкс.
        let config = HallConfig::new(
            4,
            0,
            60 * ANGLE_MULTIPLIER as i16,
            HallEdge::Falling,
            937,
            156,
            false,
            false,
        );
        if let Ok(config) = config {
            bench::init(config, true);
        }
    }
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
            #[cfg(feature = "bench_hall")]
            bench::force_off();
            engine.engine_stopped();
        }

        #[cfg(feature = "bench_hall")]
        {
            if bench::take_stroke() {
                engine.rotation_timeout.set(20);
            }
            bench::update_enable(engine.rotation_stopped());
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
