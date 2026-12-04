//! Конфигурация расписания зажигания.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IgnitionScheduleConfig {
    /// Номер зуба ВМТ в цикле 720°, нумерация с 1 до `2 * wheel_teeth`.
    pub tdc_cog: u16,
    /// Нулевой индекс логического канала, для которого строится расписание.
    pub channel: u8,
    /// Общее число логических каналов; применяется также для защиты индекса.
    pub channel_count: u8,
    /// Длительность накопления катушки в тактах Timer1.
    pub dwell_ticks: u16,
    /// Минимальная защитная задержка перед накоплением катушки, в тактах Timer1.
    pub dead_time_ticks: u16,
}
