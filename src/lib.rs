#![cfg_attr(target_arch = "avr", no_std)]
#![cfg_attr(target_arch = "avr", feature(abi_avr_interrupt))]

pub mod engine_core;

#[cfg(target_arch = "avr")]
mod system_timer;
