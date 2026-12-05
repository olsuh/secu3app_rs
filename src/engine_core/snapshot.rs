//! Снимок состояния двигателя для отладочного вывода.
//!
//! Снимок не управляет выходами и не читает EEPROM: он только собирает уже
//! известные поля `EngineCore` и `CkpsState` в переносимую структуру. Флаги
//! отказов, которые на AVR живут в статике прерываний, передаются явно через
//! [`EngineFaults`], поэтому модуль одинаково работает на хосте и на AVR.
//!
//! Формат для передачи по проводу описан в [`super::debug_frame`].

use super::EngineMode;

/// Явные признаки отказов, которые нельзя получить из `EngineCore` на хосте.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EngineFaults {
    /// Переполнение очереди захватов CKPS.
    pub capture_overflow: bool,
    /// Переполнение очереди сработавших событий Timer1.
    pub timed_event_overflow: bool,
    /// Вращение остановлено по таймауту.
    pub stopped: bool,
}

/// Переносимый снимок состояния двигателя.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EngineStateSnapshot {
    /// Текущий режим двигателя.
    pub mode: EngineMode,
    /// Номер зуба в цикле 720°.
    pub cog: u16,
    /// Номер зуба в пределах одного оборота.
    pub cog360: u16,
    /// Частота вращения, мин⁻¹.
    pub rpm: u16,
    /// Опорный пропуск колеса распознан.
    pub synchronized: bool,
    /// Зафиксированный угол опережения в единицах `ANGLE_MULTIPLIER`.
    pub advance_angle: i16,
    /// Разрешение зажигания в декодере.
    pub ignition_enabled: bool,
    /// Ошибка геометрии или положения опорного пропуска.
    pub decoder_error: bool,
    /// Планировщик не смог поставить событие в очередь.
    pub schedule_failed: bool,
    /// Переполнение очереди захватов CKPS.
    pub capture_overflow: bool,
    /// Переполнение очереди сработавших событий Timer1.
    pub timed_event_overflow: bool,
    /// Вращение остановлено по таймауту.
    pub stopped: bool,
}

impl EngineStateSnapshot {
    /// Есть ли хотя бы один признак отказа.
    pub fn faulted(&self) -> bool {
        self.decoder_error
            || self.schedule_failed
            || self.capture_overflow
            || self.timed_event_overflow
            || self.stopped
    }

    /// Разрешён ли стендовый выход по этому снимку.
    ///
    /// Совпадает с политикой `EngineCore::ignition_enable_conditions`:
    /// нужна синхронизация и отсутствие любых отказов.
    pub fn output_allowed(&self) -> bool {
        self.synchronized && !self.faulted()
    }
}
