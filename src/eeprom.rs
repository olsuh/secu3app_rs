//! Низкоуровневый доступ к EEPROM ATmega1284P.

/// Ёмкость EEPROM ATmega1284P: 4096 байт.
pub const EEPROM_CAPACITY: u16 = 4096;

/// Ошибка чтения EEPROM.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EepromReadError {
    /// Отдельный адрес выходит за пределы 4096 байт EEPROM.
    AddressOutOfRange,
    /// Смещение и размер вместе выходят за границы EEPROM.
    RegionOutOfRange,
    /// Сумма смещения и размера переполнила адресный тип.
    AddressOverflow,
}

/// Проверяет границы непрерывного читаемого региона.
pub fn validate_region(offset: u16, len: u16) -> Result<(), EepromReadError> {
    let end = u32::from(offset)
        .checked_add(u32::from(len))
        .ok_or(EepromReadError::AddressOverflow)?;
    if end > u32::from(EEPROM_CAPACITY) {
        return Err(EepromReadError::RegionOutOfRange);
    }
    Ok(())
}

#[cfg(target_arch = "avr")]
fn wait_until_idle(eeprom: &avr_device::atmega1284p::EEPROM) {
    while eeprom.eecr().read().eepe().bit_is_set() {}
}

#[cfg(target_arch = "avr")]
/// Читает один байт EEPROM ATmega1284P.
///
/// Сначала ожидается завершение записи через флаг EEPE. Затем адрес записывается
/// в EEAR и бит EERE устанавливается в EECR. Регистр EEDR содержит прочитанное
/// значение после выполнения операции. Принимается только адрес 0..4095.
pub fn read_byte(
    eeprom: &avr_device::atmega1284p::EEPROM,
    address: u16,
) -> Result<u8, EepromReadError> {
    if address >= EEPROM_CAPACITY {
        return Err(EepromReadError::AddressOutOfRange);
    }

    avr_device::interrupt::free(|_| {
        wait_until_idle(eeprom);
        eeprom.eear().write(|w| unsafe { w.eear().bits(address) });
        eeprom.eecr().modify(|_, w| w.eere().set_bit());
        Ok(eeprom.eedr().read().eedr().bits())
    })
}

#[cfg(target_arch = "avr")]
/// Читает непрерывный регион EEPROM в существующий буфер SRAM.
///
/// Операция не выделяет память и не запускает запись: отдельно проверяется
/// граница адреса 4096 и затем читается каждый байт. Реализация не применяет
/// прочитанные параметры к CKPS и не связывается с EEPROM-выбором по jumper.
pub fn read_region(
    eeprom: &avr_device::atmega1284p::EEPROM,
    offset: u16,
    destination: &mut [u8],
) -> Result<(), EepromReadError> {
    let len = u16::try_from(destination.len()).map_err(|_| EepromReadError::RegionOutOfRange)?;
    validate_region(offset, len)?;
    for (index, output) in destination.iter_mut().enumerate() {
        let address = u16::from(offset)
            .checked_add(index as u16)
            .ok_or(EepromReadError::AddressOverflow)?;
        *output = read_byte(eeprom, address)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atmega1284p_eeprom_capacity_and_regions_are_checked() {
        assert_eq!(EEPROM_CAPACITY, 4096);
        assert_eq!(validate_region(0, 4096), Ok(()));
        assert_eq!(validate_region(4095, 1), Ok(()));
        assert_eq!(
            validate_region(4095, 2),
            Err(EepromReadError::RegionOutOfRange)
        );
        assert_eq!(
            validate_region(u16::MAX, 1),
            Err(EepromReadError::RegionOutOfRange)
        );
    }
}
