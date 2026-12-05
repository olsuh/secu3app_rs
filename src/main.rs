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
#[cfg(feature = "bench_debug_uart")]
use secu3app_core::engine_core::{EngineFaults, bench_uart};
#[cfg(feature = "bench_hall")]
use secu3app_core::engine_core::{HallConfig, HallEdge, bench};
#[cfg(feature = "bench_ckps")]
use secu3app_core::engine_core::{IgnitionScheduleConfig, bench_ckps};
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
    #[cfg(feature = "bench_debug_uart")]
    bench_uart::init();
    sensor_snapshot::init(&dp.ADC);
    #[cfg(not(feature = "bench_hall"))]
    init_ckps_capture();
    #[cfg(feature = "bench_ckps")]
    bench_ckps::init(true);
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
    #[cfg(feature = "bench_ckps")]
    {
        // Демонстрационное расписание стенда, а не калибровка двигателя:
        // 60-2, ВМТ на 20-м зубе, один канал, dwell ~3 мс и dead time ~0,5 мс
        // при такте Timer1 3,2 мкс.
        let configured = engine
            .ckps
            .configure_ignition_schedule(IgnitionScheduleConfig {
                tdc_cog: 20,
                channel: 0,
                channel_count: 1,
                dwell_ticks: 937,
                dead_time_ticks: 156,
            });
        debug_assert!(configured);
    }
    engine.rotation_timeout.set(20);

    loop {
        watchdog::reset();
        let cog_changed = engine.poll_cog_changed();
        #[cfg(not(feature = "bench_ckps"))]
        let _ = cog_changed;
        let _ = engine.poll_timed_event();

        let stopped = engine.rotation_stopped();
        if stopped {
            #[cfg(feature = "bench_hall")]
            bench::force_off();
            #[cfg(feature = "bench_ckps")]
            bench_ckps::force_off();
            engine.engine_stopped();
        }

        #[cfg(feature = "bench_hall")]
        {
            if bench::take_stroke() {
                engine.rotation_timeout.set(20);
            }
            bench::update_enable(stopped);
        }

        #[cfg(feature = "bench_ckps")]
        {
            if cog_changed {
                engine.rotation_timeout.set(20);
            }
            let capture_overflow = engine.capture_overflowed();
            bench_ckps::update_enable(engine.ignition_enable_conditions(capture_overflow, stopped));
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
        #[cfg(feature = "bench_debug_uart")]
        {
            let faults = EngineFaults {
                capture_overflow: engine.capture_overflowed(),
                timed_event_overflow: engine.timed_event_overflowed(),
                stopped,
            };
            bench_uart::poll(&engine.snapshot(faults));
        }

        let _ = engine.take_stroke_event();
        let _ = engine.ckps.take_stroke_event();
    }
}
