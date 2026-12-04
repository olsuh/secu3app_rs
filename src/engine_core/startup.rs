//! Startup-выбор источника CKPS-параметров (EEPROM или flash reserve).

use crate::parameter_store::{
    ParameterFallbackError, ParameterRecordConfig, ParameterRecordSource,
};

use super::parameters::{
    CkpsParameterDecodeError, CkpsParameterError, CkpsParameterOffsets, CkpsParameterSettings,
};

/// Состояние попытки startup-загрузки CKPS-параметров.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CkpsStartupStatus {
    /// Loader еще не был запущен или встроенная прошивка не включает stage.
    NotAttempted,
    /// Compile-time source policy готова, но конфигурация адресов не загружена.
    PolicyReady(CkpsStartupSourcePolicy),
    /// Валидная запись применена и сохранен её источник.
    Applied(ParameterRecordSource),
    /// Loader завершился с ошибкой; прежние CKPS-настройки сохранены.
    Failed,
}

/// Неприменённый результат выбора startup policy по jumper.
///
/// Содержит selected policy и гарантирует, что реальные параметры не загружены:
/// этот снимок не имеет EEPROM offsets, flash address или payload buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CkpsStartupPolicySnapshot {
    pub policy: CkpsStartupSourcePolicy,
}

impl CkpsStartupPolicySnapshot {
    /// Проверяет, совпадает ли snapshot с явной startup-конфигурацией.
    ///
    /// Этот метод не читает EEPROM/flash и не применяет параметры. Он только
    /// запрещает передать в loader политику, отличную от snapshot jumper.
    pub fn validate(
        self,
        source_policy: CkpsStartupSourcePolicy,
    ) -> Result<(), CkpsStartupSourcePolicy> {
        if self.policy == source_policy {
            Ok(())
        } else {
            Err(source_policy)
        }
    }
}

/// Конфигурация startup-загрузки CKPS-параметров.
///
/// EEPROM и flash reserve имеют разные смещения записи, но одинаковый
/// `CkpsParameterOffsets` внутри payload. Размеры и адреса передаются явно:
/// они должны быть получены из одного сверенного C-профиля.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CkpsStartupLoadConfig {
    /// Конфигурация основной EEPROM-записи.
    pub eeprom_record: ParameterRecordConfig,
    /// Конфигурация reserve-записи во flash.
    pub flash_record: ParameterRecordConfig,
    /// Смещения CKPS-полей внутри payload каждой записи.
    pub offsets: CkpsParameterOffsets,
    /// Начальное число захватов до поиска синхронизации.
    pub skip_teeth: u16,
    /// Политика выбора основной записи и flash reserve.
    pub source_policy: CkpsStartupSourcePolicy,
}

/// Политика startup-выбора параметров CKPS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CkpsStartupSourcePolicy {
    /// Использовать только EEPROM-запись.
    EepromOnly,
    /// Использовать только резервную flash-запись.
    FlashReserveOnly,
    /// Сначала EEPROM; при CRC mismatch читать flash reserve.
    EepromThenFlashReserve,
}

/// Результат успешной startup-загрузки CKPS-параметров.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CkpsStartupLoadResult {
    /// Источник валидной записи: EEPROM или flash reserve.
    pub source: ParameterRecordSource,
    /// Декодированные и применённые настройки CKPS.
    pub settings: CkpsParameterSettings,
}

/// Ошибка startup-загрузки CKPS-параметров.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CkpsStartupLoadError<E> {
    /// Ошибка EEPROM/flash record, reader или CRC fallback.
    Fallback(ParameterFallbackError<E>),
    /// Валидный payload не содержит ожидаемые CKPS-поля.
    Decode(CkpsParameterDecodeError),
    /// Декодированные настройки отклонены CKPS geometry validation.
    Parameter(CkpsParameterError),
}

/// Ошибка явной загрузки по snapshot jumper policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CkpsStartupPolicyLoadError<E> {
    /// Snapshot policy не совпадает с явной startup-конфигурацией.
    PolicyMismatch {
        snapshot: CkpsStartupSourcePolicy,
        configured: CkpsStartupSourcePolicy,
    },
    /// Ошибка загрузки, decode или CKPS validation после совпадения policy.
    Load(CkpsStartupLoadError<E>),
}
