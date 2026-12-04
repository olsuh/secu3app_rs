#![cfg_attr(target_arch = "avr", no_std)]
#![cfg_attr(target_arch = "avr", feature(abi_avr_interrupt))]
#![cfg_attr(target_arch = "avr", feature(asm_experimental_arch))]

pub mod eeprom;
pub mod eeprom_layout;
pub mod engine_core;
pub mod flash;
pub mod jumper;
pub mod parameter_store;
pub mod timing;

#[cfg(target_arch = "avr")]
pub mod system_timer;
