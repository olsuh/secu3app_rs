// SECU-3 Rust firmware entry point.

#![no_std]
#![no_main]

use panic_halt as _;

#[unsafe(no_mangle)]
pub extern "C" fn main() -> ! {
    loop {}
}