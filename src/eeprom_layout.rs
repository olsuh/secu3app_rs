use core::convert::TryFrom;

/// Диапазон байтов EEPROM: начальный адрес и длина региона.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EepromRegion {
    /// Смещение первого байта региона от начала EEPROM.
    pub offset: u16,
    /// Размер региона в байтах.
    pub len: u16,
}

/// Рассчитанная карта C `eeprom_data_t` для конкретного профиля прошивки.
///
/// Размеры `params_t`, `f_data_t`, LTFT-карты и EEPROM передаются явно:
/// они зависят от C-профиля и не должны подменяться предположительными
/// значениями. Смещения соответствуют packed-размещению из `Makefile_gcc`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EepromLayout {
    /// Неиспользуемый байт по адресу 0.
    pub unused: EepromRegion,
    /// Полная структура C `params_t`, включая завершающий CRC.
    pub parameters: EepromRegion,
    /// CRC `params_t`, последние два байта структуры.
    pub parameters_crc: EepromRegion,
    /// Биты ошибок Check Engine.
    pub errors: EepromRegion,
    /// Зарезервированное поле рядом с ошибками.
    pub errors_reserved: EepromRegion,
    /// Счётчик пройденного расстояния.
    pub odometer: EepromRegion,
    /// Зарезервированный байт после счётчика расстояния.
    pub odometer_reserved: EepromRegion,
    /// Счётчик израсходованного топлива.
    pub consumed_fuel: EepromRegion,
    /// Зарезервированный байт после счётчика топлива.
    pub fuel_reserved: EepromRegion,
    /// Полная структура C `f_data_t`, включая завершающий checksum.
    pub tables: EepromRegion,
    /// CRC `f_data_t`, последние два байта структуры.
    pub tables_crc: EepromRegion,
    /// Карта LTFT для первого набора топлива.
    pub ltft1: EepromRegion,
    /// CRC первой карты LTFT.
    pub ltft1_crc: EepromRegion,
    /// Карта LTFT для второго набора топлива.
    pub ltft2: EepromRegion,
    /// CRC второй карты LTFT.
    pub ltft2_crc: EepromRegion,
    /// Резервный массив фиксированного размера из C `eeprom_data_t`.
    pub reserved: EepromRegion,
    /// Идентификатор платформы в последних четырёх байтах структуры.
    pub magic: EepromRegion,
    /// Полный размер рассчитанной структуры в байтах.
    pub total_bytes: u16,
}

impl EepromLayout {
    /// Рассчитывает смещения C `eeprom_data_t` с проверкой размеров.
    ///
    /// `params_size` и `tables_size` должны быть получены из того же C build
    /// profile, что и прошивка. `ltft_map_size` — число байтов одной LTFT-карты,
    /// `eeprom_capacity` — доступный объём EEPROM в байтах. Расчёт не читает
    /// EEPROM и не подтверждает, что переданные размеры соответствуют C build.
    pub fn calculate(
        params_size: u16,
        tables_size: u16,
        ltft_map_size: u16,
        eeprom_capacity: u16,
    ) -> Result<Self, EepromLayoutError> {
        if params_size < 2 || tables_size < 2 {
            return Err(EepromLayoutError::RecordTooSmall);
        }
        if ltft_map_size == 0 {
            return Err(EepromLayoutError::LtftMapEmpty);
        }

        let mut cursor = 0usize;
        let unused = take_region(&mut cursor, 1)?;
        let parameters = take_region(&mut cursor, usize::from(params_size))?;
        let parameters_crc = EepromRegion {
            offset: parameters.offset + parameters.len - 2,
            len: 2,
        };
        let errors = take_region(&mut cursor, 4)?;
        let errors_reserved = take_region(&mut cursor, 4)?;
        let odometer = take_region(&mut cursor, 4)?;
        let odometer_reserved = take_region(&mut cursor, 1)?;
        let consumed_fuel = take_region(&mut cursor, 4)?;
        let fuel_reserved = take_region(&mut cursor, 1)?;
        let tables = take_region(&mut cursor, usize::from(tables_size))?;
        let tables_crc = EepromRegion {
            offset: tables.offset + tables.len - 2,
            len: 2,
        };
        let ltft1 = take_region(&mut cursor, usize::from(ltft_map_size))?;
        let ltft1_crc = take_region(&mut cursor, 2)?;
        let ltft2 = take_region(&mut cursor, usize::from(ltft_map_size))?;
        let ltft2_crc = take_region(&mut cursor, 2)?;
        let reserved = take_region(&mut cursor, 156)?;
        let magic = take_region(&mut cursor, 4)?;

        if cursor > usize::from(eeprom_capacity) {
            return Err(EepromLayoutError::CapacityExceeded {
                required: cursor,
                capacity: eeprom_capacity,
            });
        }
        let total_bytes =
            u16::try_from(cursor).map_err(|_| EepromLayoutError::AddressOutOfRange)?;

        Ok(Self {
            unused,
            parameters,
            parameters_crc,
            errors,
            errors_reserved,
            odometer,
            odometer_reserved,
            consumed_fuel,
            fuel_reserved,
            tables,
            tables_crc,
            ltft1,
            ltft1_crc,
            ltft2,
            ltft2_crc,
            reserved,
            magic,
            total_bytes,
        })
    }
}

fn take_region(cursor: &mut usize, len: usize) -> Result<EepromRegion, EepromLayoutError> {
    let offset = *cursor;
    let end = offset
        .checked_add(len)
        .ok_or(EepromLayoutError::ArithmeticOverflow)?;
    if end > usize::from(u16::MAX) {
        return Err(EepromLayoutError::AddressOutOfRange);
    }
    let region = EepromRegion {
        offset: u16::try_from(offset).map_err(|_| EepromLayoutError::AddressOutOfRange)?,
        len: u16::try_from(len).map_err(|_| EepromLayoutError::AddressOutOfRange)?,
    };
    *cursor = end;
    Ok(region)
}

/// Причина отказа при расчёте карты EEPROM.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EepromLayoutError {
    /// `params_t` или `f_data_t` не вмещает поле CRC.
    RecordTooSmall,
    /// Размер карты LTFT не может быть нулевым.
    LtftMapEmpty,
    /// Арифметика смещений переполнилась.
    ArithmeticOverflow,
    /// Смещение или размер региона не помещается в адресный тип C EEPROM API.
    AddressOutOfRange,
    /// Рассчитанная структура выходит за пределы переданного объёма EEPROM.
    CapacityExceeded {
        /// Требуемый размер структуры в байтах.
        required: usize,
        /// Доступный объём EEPROM в байтах.
        capacity: u16,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_matches_packed_c_field_order_for_given_component_sizes() {
        let layout = EepromLayout::calculate(20, 30, 4, 256).unwrap();
        assert_eq!(layout.unused, EepromRegion { offset: 0, len: 1 });
        assert_eq!(layout.parameters, EepromRegion { offset: 1, len: 20 });
        assert_eq!(layout.parameters_crc, EepromRegion { offset: 19, len: 2 });
        assert_eq!(layout.errors, EepromRegion { offset: 21, len: 4 });
        assert_eq!(
            layout.tables,
            EepromRegion {
                offset: 39,
                len: 30
            }
        );
        assert_eq!(layout.tables_crc, EepromRegion { offset: 67, len: 2 });
        assert_eq!(layout.ltft1, EepromRegion { offset: 69, len: 4 });
        assert_eq!(layout.ltft1_crc, EepromRegion { offset: 73, len: 2 });
        assert_eq!(layout.ltft2, EepromRegion { offset: 75, len: 4 });
        assert_eq!(layout.ltft2_crc, EepromRegion { offset: 79, len: 2 });
        assert_eq!(
            layout.reserved,
            EepromRegion {
                offset: 81,
                len: 156
            }
        );
        assert_eq!(
            layout.magic,
            EepromRegion {
                offset: 237,
                len: 4
            }
        );
        assert_eq!(layout.total_bytes, 241);
    }

    #[test]
    fn layout_rejects_small_records_and_insufficient_eeprom() {
        assert_eq!(
            EepromLayout::calculate(1, 10, 4, 256),
            Err(EepromLayoutError::RecordTooSmall)
        );
        assert_eq!(
            EepromLayout::calculate(20, 1, 4, 256),
            Err(EepromLayoutError::RecordTooSmall)
        );
        assert_eq!(
            EepromLayout::calculate(20, 30, 0, 256),
            Err(EepromLayoutError::LtftMapEmpty)
        );
        assert_eq!(
            EepromLayout::calculate(20, 30, 4, 240),
            Err(EepromLayoutError::CapacityExceeded {
                required: 241,
                capacity: 240
            })
        );
    }

    #[test]
    fn layout_rejects_regions_outside_address_range() {
        assert_eq!(
            EepromLayout::calculate(u16::MAX, 2, 1, u16::MAX),
            Err(EepromLayoutError::AddressOutOfRange)
        );
    }
}
