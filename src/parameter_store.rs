/// Размер завершающего CRC поля C `params_t` в байтах.
pub const PARAMETER_CRC_SIZE: usize = 2;

/// Вычисляет CRC-16 алгоритмом исходной прошивки C.
///
/// Используется отражённый полином `0xA001`, начальное значение `0xFFFF`
/// и нулевой XOR-out. Это соответствует `crc16()` из `sources/crc16.c`.
pub fn crc16(data: &[u8]) -> u16 {
    update_crc16(0xffff, data)
}

/// Продолжает CRC-16 с переданного состояния, как C-функция `upd_crc16()`.
///
/// `crc` — предыдущее состояние CRC; `data` — следующий непрерывный фрагмент
/// той же записи. Для расчёта CRC целого блока используйте [`crc16`].
pub fn update_crc16(mut crc: u16, data: &[u8]) -> u16 {
    for byte in data {
        crc ^= u16::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xa001
            } else {
                crc >> 1
            };
        }
    }
    crc
}

/// Проверяет byte-record параметров с CRC в последних двух байтах.
///
/// В C `params_t.crc` расположен в конце структуры, а CRC считается по
/// `sizeof(params_t) - sizeof(uint16_t)` байтам. AVR хранит `uint16_t` в
/// little-endian порядке. При успехе возвращается часть записи без CRC;
/// при несовпадении функция возвращает ошибку, не подменяя параметры.
pub fn validate_parameter_record(record: &[u8]) -> Result<&[u8], ParameterRecordError> {
    if record.len() < PARAMETER_CRC_SIZE {
        return Err(ParameterRecordError::TooShort);
    }

    let payload_len = record.len() - PARAMETER_CRC_SIZE;
    let stored = u16::from_le_bytes([record[payload_len], record[payload_len + 1]]);
    let computed = crc16(&record[..payload_len]);
    if stored != computed {
        return Err(ParameterRecordError::ChecksumMismatch { stored, computed });
    }

    Ok(&record[..payload_len])
}

/// Причина отказа при проверке CRC-завершённой записи параметров.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParameterRecordError {
    /// В записи нет двух байтов CRC.
    TooShort,
    /// Сохранённый CRC не совпадает с вычисленным по содержимому.
    ChecksumMismatch {
        /// CRC, прочитанный из последних двух байтов записи.
        stored: u16,
        /// CRC, вычисленный по всем байтам перед полем CRC.
        computed: u16,
    },
}

/// Описание записи параметров в EEPROM.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParameterRecordConfig {
    /// Смещение начала записи в EEPROM.
    pub offset: u16,
    /// Размер полезной части C `params_t` без завершающего CRC.
    pub payload_size: u16,
}

impl ParameterRecordConfig {
    /// Полный размер записи: полезная часть плюс два байта CRC.
    pub fn record_size(&self) -> Result<usize, ParameterLoadError<()>> {
        let total = u32::from(self.payload_size).saturating_add(PARAMETER_CRC_SIZE as u32);
        if total > usize::MAX as u32 {
            return Err(ParameterLoadError::AddressOverflow);
        }
        Ok(total as usize)
    }

    /// Проверяет, что конфигурация не выходит за диапазон адресов.
    pub fn validate(&self) -> Result<(), ParameterLoadError<()>> {
        let end = u32::from(self.offset)
            .checked_add(u32::from(self.payload_size))
            .ok_or(ParameterLoadError::AddressOverflow)?
            .checked_add(PARAMETER_CRC_SIZE as u32)
            .ok_or(ParameterLoadError::AddressOverflow)?;
        if end > u32::from(u16::MAX) + 1 {
            return Err(ParameterLoadError::AddressOverflow);
        }
        Ok(())
    }
}

/// Ошибка чтения и проверки записи параметров.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParameterLoadError<E> {
    /// Ошибка низкоуровневого читателя EEPROM.
    Read(E),
    /// Ошибка формата или CRC записи.
    Record(ParameterRecordError),
    /// Смещение или размер записи вышли за адресный диапазон.
    AddressOverflow,
    /// Размер буфера меньше полного размера записи.
    BufferTooSmall,
}

/// Читает байты параметров и проверяет завершающий CRC.
///
/// `read_byte` должен читать один байт по абсолютному адресу EEPROM.
/// Конфигурация задаёт смещение и известный размер полезной части C
/// `params_t`; функция не подставляет предполагаемый размер и не загружает
/// резервный flash-record. При успешной проверке возвращается payload-блок
/// внутри переданного буфера.
pub fn load_parameter_record<E, F>(
    config: ParameterRecordConfig,
    record: &mut [u8],
    mut read_byte: F,
) -> Result<&[u8], ParameterLoadError<E>>
where
    F: FnMut(u16) -> Result<u8, E>,
{
    let record_size = config
        .record_size()
        .map_err(|_| ParameterLoadError::AddressOverflow)?;
    if record.len() < record_size {
        return Err(ParameterLoadError::BufferTooSmall);
    }
    config
        .validate()
        .map_err(|_| ParameterLoadError::AddressOverflow)?;

    for index in 0..record_size {
        let address = u32::from(config.offset)
            .checked_add(index as u32)
            .ok_or(ParameterLoadError::AddressOverflow)?;
        let address = u16::try_from(address).map_err(|_| ParameterLoadError::AddressOverflow)?;
        record[index] = read_byte(address).map_err(ParameterLoadError::Read)?;
    }

    validate_parameter_record(&record[..record_size]).map_err(ParameterLoadError::Record)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc16_matches_c_reference_vector_and_incremental_update() {
        let data = b"123456789";
        assert_eq!(crc16(data), 0x4b37);

        let partial = crc16(&data[..4]);
        assert_eq!(update_crc16(partial, &data[4..]), 0x4b37);
    }

    #[test]
    fn parameter_record_requires_and_checks_trailing_little_endian_crc() {
        let record = b"123456789\x37\x4b";
        assert_eq!(validate_parameter_record(record), Ok(&record[..9]));

        let corrupted = b"123456788\x37\x4b";
        assert!(matches!(
            validate_parameter_record(corrupted),
            Err(ParameterRecordError::ChecksumMismatch {
                stored: 0x4b37,
                computed: _
            })
        ));
    }

    #[test]
    fn parameter_record_rejects_missing_crc_bytes() {
        assert_eq!(
            validate_parameter_record(&[]),
            Err(ParameterRecordError::TooShort)
        );
        assert_eq!(
            validate_parameter_record(&[0xff]),
            Err(ParameterRecordError::TooShort)
        );
    }

    #[test]
    fn load_parameter_record_reads_absolute_offsets_and_validates_crc() {
        let config = ParameterRecordConfig {
            offset: 1,
            payload_size: 9,
        };
        let mut record = [0u8; 11];
        let bytes = b"123456789\x37\x4b";
        let loaded = load_parameter_record(config, &mut record, |address| {
            let index = usize::from(address - 1);
            Ok::<u8, ()>(bytes[index])
        })
        .unwrap();
        assert_eq!(loaded, &bytes[..9]);
        assert_eq!(&record[9..], b"\x37\x4b");
    }

    #[test]
    fn load_parameter_record_rejects_corruption_and_small_buffers() {
        let config = ParameterRecordConfig {
            offset: 1,
            payload_size: 9,
        };
        let mut record = [0u8; 11];
        let bytes = b"123456788\x37\x4b";
        let result = load_parameter_record(config, &mut record, |address| {
            let index = usize::from(address - 1);
            Ok::<u8, ()>(bytes[index])
        });
        assert!(matches!(
            result,
            Err(ParameterLoadError::Record(
                ParameterRecordError::ChecksumMismatch { .. }
            ))
        ));

        let mut small = [0u8; 10];
        let result = load_parameter_record(config, &mut small, |_| Ok::<u8, ()>(0));
        assert_eq!(result, Err(ParameterLoadError::BufferTooSmall));
    }

    #[test]
    fn load_parameter_record_propagates_reader_errors() {
        let config = ParameterRecordConfig {
            offset: 1,
            payload_size: 2,
        };
        let mut record = [0u8; 4];
        let result = load_parameter_record(config, &mut record, |_| Err::<u8, u8>(0xa5));
        assert_eq!(result, Err(ParameterLoadError::Read(0xa5)));
    }
}
