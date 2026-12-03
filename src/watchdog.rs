const WDTCSR: *mut u8 = 0x60 as *mut u8;
const MCUSR: *mut u8 = 0x54 as *mut u8;
const WDCE: u8 = 1 << 4;
const WDE: u8 = 1 << 3;
const WDP0: u8 = 1 << 0;
const WDRF: u8 = 1 << 3;

pub fn turn_off() {
    unsafe {
        avr_device::interrupt::disable();
        avr_device::asm::wdr();
        core::ptr::write_volatile(MCUSR, core::ptr::read_volatile(MCUSR) & !WDRF);
        core::ptr::write_volatile(WDTCSR, WDCE | WDE);
        core::ptr::write_volatile(WDTCSR, 0);
        avr_device::interrupt::enable();
    }
}

pub fn start_32ms() {
    unsafe {
        if core::ptr::read_volatile(WDTCSR) & WDE != 0 {
            return;
        }
        core::ptr::write_volatile(WDTCSR, WDCE | WDE);
        core::ptr::write_volatile(WDTCSR, WDP0 | WDE);
    }
}

pub fn reset() {
    avr_device::asm::wdr();
}
