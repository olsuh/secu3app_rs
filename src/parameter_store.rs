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
}
