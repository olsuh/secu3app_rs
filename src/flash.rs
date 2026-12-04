//! Низкоуровневое чтение байтов флеша ATmega1284P.

/// Размер флеша ATmega1284P в байтах.
pub const FLASH_CAPACITY: u32 = 128 * 1024;

/// Ошибка чтения адреса flash-памяти.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlashReadError {
    /// Адрес больше или равен размеру флеша 128 КБ.
    AddressOutOfRange,
    /// Диапазон вышел за границы флеша.
    RegionOutOfRange,
    /// Конец диапазона переполнил адресный тип.
    AddressOverflow,
}

/// Проверяет границы непрерывного региона flash-памяти.
pub fn validate_region(offset: u32, len: u32) -> Result<(), FlashReadError> {
    let end = offset
        .checked_add(len)
        .ok_or(FlashReadError::AddressOverflow)?;
    if end > FLASH_CAPACITY {
        return Err(FlashReadError::RegionOutOfRange);
    }
    Ok(())
}

#[cfg(target_arch = "avr")]
/// Читает один байт из flash по byte-адресу через `ELPM`.
///
/// `RAMPZ` содержит старший байт полного 32-битного адреса, а регистр Z —
/// младшие 16 бит. Адрес явный: функция не вычисляет расположение
/// `fw_data.def_param` и не предполагает reserve address исходного C.
pub fn read_byte(cpu: &avr_device::atmega1284p::CPU, address: u32) -> Result<u8, FlashReadError> {
    if address >= FLASH_CAPACITY {
        return Err(FlashReadError::AddressOutOfRange);
    }

    let old_rampz = cpu.rampz().read().bits();
    cpu.rampz()
        .write(|w| unsafe { w.bits((address >> 16) as u8) });

    let lo = (address & 0xff) as u8;
    let hi = ((address >> 8) & 0xff) as u8;
    let byte: u8;
    unsafe {
        core::arch::asm!(
            "mov r30, {lo}",
            "mov r31, {hi}",
            "elpm {byte}, Z",
            lo = in(reg) lo,
            hi = in(reg) hi,
            byte = out(reg) byte,
            options(nomem, nostack)
        );
    }

    cpu.rampz().write(|w| unsafe { w.bits(old_rampz) });
    Ok(byte)
}

#[cfg(target_arch = "avr")]
/// Читает непрерывный flash-регион в буфер SRAM.
pub fn read_region(
    cpu: &avr_device::atmega1284p::CPU,
    offset: u32,
    destination: &mut [u8],
) -> Result<(), FlashReadError> {
    let len = u32::try_from(destination.len()).map_err(|_| FlashReadError::RegionOutOfRange)?;
    validate_region(offset, len)?;
    for (index, output) in destination.iter_mut().enumerate() {
        let address = offset
            .checked_add(index as u32)
            .ok_or(FlashReadError::AddressOverflow)?;
        *output = read_byte(cpu, address)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atmega1284p_flash_capacity_and_regions_are_checked() {
        assert_eq!(FLASH_CAPACITY, 131072);
        assert_eq!(validate_region(0, FLASH_CAPACITY), Ok(()));
        assert_eq!(validate_region(FLASH_CAPACITY - 1, 1), Ok(()));
        assert_eq!(
            validate_region(FLASH_CAPACITY - 1, 2),
            Err(FlashReadError::RegionOutOfRange)
        );
        assert_eq!(
            validate_region(u32::MAX, 1),
            Err(FlashReadError::AddressOverflow)
        );
    }
}
