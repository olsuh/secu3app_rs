#![cfg_attr(target_arch = "avr", no_std)]
#![cfg_attr(target_arch = "avr", feature(abi_avr_interrupt))]
#![cfg_attr(target_arch = "avr", feature(asm_experimental_arch))]

#[cfg(all(feature = "bench_hall", feature = "bench_ckps"))]
compile_error!("bench_hall и bench_ckps взаимоисключающие: PD4 не может обслуживать два стенда");

pub mod eeprom;
pub mod eeprom_layout;
pub mod engine_core;
pub mod flash;
pub mod jumper;
pub mod parameter_store;
pub mod timing;

#[cfg(target_arch = "avr")]
pub mod system_timer;
