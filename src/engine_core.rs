#[cfg(target_arch = "avr")]
use crate::system_timer::TimerContext;

#[cfg(not(target_arch = "avr"))]
#[derive(Clone, Copy, Default)]
pub struct TimerContext {
    pub start: u16,
    pub time: u16,
    pub fired: bool,
}

#[cfg(not(target_arch = "avr"))]
impl TimerContext {
    pub const fn stopped() -> Self {
        Self {
            start: 0,
            time: 0,
            fired: false,
        }
    }
    pub fn set(&mut self, ticks: u16) {
        self.start = 0;
        self.time = ticks;
        self.fired = false;
    }
    pub fn is_fired(&mut self) -> bool {
        self.fired
    }
}

#[cfg(target_arch = "avr")]
use avr_device::interrupt::{Mutex, free};
#[cfg(target_arch = "avr")]
use core::cell::Cell;
#[cfg(target_arch = "avr")]
use core::cell::RefCell;

#[cfg(target_arch = "avr")]
use crate::timing::IgnitionEvent;
#[cfg(not(target_arch = "avr"))]
use crate::timing::IgnitionQueue;
use crate::timing::{ANGLE_MULTIPLIER, IgnitionAction, QueueFull, WheelTiming};

#[cfg(feature = "fuel_inject")]
const MAX_INJECTION_CHANNELS: usize = MAX_CKPS_CHANNELS as usize;

#[cfg(feature = "fuel_inject")]
const FULL_CYCLE_ANGLE: i32 = 720 * ANGLE_MULTIPLIER as i32;

/// Максимум логических каналов совпадает с `IGN_CHANNELS_MAX` в исходном CKPS.
const MAX_CKPS_CHANNELS: u8 = 8;

#[cfg(feature = "fuel_inject")]
/// Число зубьев, на которое исходный алгоритм запрещает повторный захват канала.
const INJECTION_SKIP_TEETH_AFTER_PLAN: u8 = 4;

#[cfg(target_arch = "avr")]
static CKPS_CAPTURES: Mutex<RefCell<CaptureQueue<4>>> =
    Mutex::new(RefCell::new(CaptureQueue::new()));
#[cfg(target_arch = "avr")]
static CKPS_CAPTURE_OVERFLOW: Mutex<Cell<bool>> = Mutex::new(Cell::new(false));

struct CaptureQueue<const N: usize> {
    captures: [Option<u16>; N],
    head: usize,
    tail: usize,
    len: usize,
}

impl<const N: usize> CaptureQueue<N> {
    const fn new() -> Self {
        Self {
            captures: [None; N],
            head: 0,
            tail: 0,
            len: 0,
        }
    }

    fn push(&mut self, capture: u16) -> Result<(), QueueFull> {
        if N == 0 || self.len == N {
            return Err(QueueFull);
        }
        self.captures[self.head] = Some(capture);
        self.head = (self.head + 1) % N;
        self.len += 1;
        Ok(())
    }

    fn pop(&mut self) -> Option<u16> {
        if self.len == 0 {
            return None;
        }
        let capture = self.captures[self.tail].take();
        self.tail = (self.tail + 1) % N;
        self.len -= 1;
        capture
    }

    #[cfg(target_arch = "avr")]
    fn clear(&mut self) {
        self.captures = [None; N];
        self.head = 0;
        self.tail = 0;
        self.len = 0;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineMode {
    Start,
    Idle,
    Work,
}

/// Состояние попытки startup-загрузки CKPS-параметров.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CkpsStartupStatus {
    /// Loader еще не был запущен или встроенная прошивка не включает stage.
    NotAttempted,
    /// Compile-time source policy готова, но конфигурация адресов не загружена.
    PolicyReady(CkpsStartupSourcePolicy),
    /// Валидная запись применена и сохранен её источник.
    Applied(crate::parameter_store::ParameterRecordSource),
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CkpsConfig {
    /// Число позиций зубьев на оборот, включая отсутствующие зубья.
    /// Для стандартного колеса 60-2 значение равно 60.
    pub wheel_teeth: u16,
    /// Число отсутствующих зубьев на колесе; для 60-2 равно 2.
    pub missing_teeth: u8,
    /// Число начальных захватов, используемых для стабилизации оценки периода.
    pub skip_teeth: u16,
    /// Порог обнаружения пропуска в формате Q8: 640 означает 2,5 периода.
    pub missing_threshold_factor: u16,
    /// Длительность импульса зажигания в зубах при режиме без DWELL_CONTROL.
    pub ignition_cogs: u8,
}

impl CkpsConfig {
    /// Возвращает параметры стандартного колеса 60-2 и начального пропуска 12 зубьев.
    pub const fn default_missing_two() -> Self {
        Self {
            wheel_teeth: 60,
            missing_teeth: 2,
            skip_teeth: 12,
            missing_threshold_factor: 640,
            ignition_cogs: 10,
        }
    }
}

/// Ошибка проверки параметров синхронизации, прочитанных из конфигурации.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CkpsParameterError {
    /// Число позиций колеса не поддерживается расчётной геометрией.
    UnsupportedWheelGeometry,
    /// Число отсутствующих зубьев не меньше числа позиций колеса.
    MissingTeethOutOfRange,
    /// Количество каналов должно быть в диапазоне от 1 до 8.
    ChannelCountOutOfRange,
    /// Базовый зуб ВМТ выходит за границы цикла 720°.
    BaseTdcCogOutOfRange,
    /// Индекс канала отсутствует в заданном количестве каналов.
    ChannelIndexOutOfRange,
    #[cfg(feature = "fuel_inject")]
    /// Низшая/старшая тетрада параметра не содержит режим 0, 1 или 2.
    InvalidInjectionAngleMode,
    #[cfg(feature = "fuel_inject")]
    /// Перевод параметра фазы из масштаба ×16 в ×32 выходит за диапазон i16.
    InjectionPhaseOutOfRange,
    #[cfg(feature = "fuel_inject")]
    /// Тетрада конфигурации впрыска содержит неизвестный режим.
    InvalidInjectionConfigMode,
    #[cfg(feature = "fuel_inject")]
    /// Число впрысков не совместимо с числом цилиндров.
    InvalidSquirtCount,
}

/// Подмножество параметров `params_t` и настроек декодера CKPS, нужное планировщикам.
///
/// Это модель уже прочитанных параметров, а не EEPROM-структура: порядок полей
/// и двоичный формат C здесь не воспроизводятся.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CkpsParameterSettings {
    /// `ckps_cogs_num`: число позиций зубьев на оборот, включая пропуски.
    pub wheel_teeth: u8,
    /// `ckps_miss_num`: число отсутствующих зубьев на колесе.
    pub missing_teeth: u8,
    /// Число начальных захватов до поиска опорного пропуска.
    pub skip_teeth: u16,
    /// `ckps_mttf`: множитель порога пропуска в формате Q8; 640 означает 2,5.
    pub missing_threshold_factor: u16,
    /// `ckps_engine_cyl`: число логических каналов двигателя (от 1 до 8).
    pub channel_count: u8,
    /// `ckps_cogs_btdc`: базовый номер зуба ВМТ; ноль нормализуется в конец цикла.
    pub base_tdc_cog: u8,
    /// `ckps_ignit_cogs`: длительность импульса зажигания в зубах.
    pub ignition_cogs: u8,
    #[cfg(feature = "fuel_inject")]
    /// `inj_timing[2]`: углы для работы на бензине и газе, градусы коленвала ×16.
    pub injection_timing_running_x16: [i16; 2],
    #[cfg(feature = "fuel_inject")]
    /// `inj_timing_crk[2]`: углы при прокрутке, бензин/газ, градусы ×16.
    pub injection_timing_cranking_x16: [i16; 2],
    #[cfg(feature = "fuel_inject")]
    /// `inj_anglespec`: режим точки импульса, младшая тетрада — бензин,
    /// старшая — газ; допустимы значения 0 (начало), 1 (середина), 2 (конец).
    pub injection_angle_spec: u8,
    #[cfg(feature = "fuel_inject")]
    /// `inj_config[2]`: режим в старшей тетраде, число впрысков в младшей.
    pub injection_config: [u8; 2],
}

/// Смещения CKPS-полей внутри packed byte-record C `params_t`.
///
/// Значения не являются расчетным layout Rust: их должен дать сверенный
/// `sizeof/offsetof` профиль того же C build. Смещения задают начала полей,
/// а типы здесь определяют размер чтения.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CkpsParameterOffsets {
    /// Смещение `ckps_cogs_btdc`.
    pub cogs_btdc: u16,
    /// Смещение `ckps_engine_cyl`.
    pub engine_cyl: u16,
    /// Смещение `ckps_cogs_num`.
    pub cogs_num: u16,
    /// Смещение `ckps_miss_num`.
    pub miss_num: u16,
    /// Смещение `ckps_mttf`.
    pub mttf: u16,
    /// Смещение `ckps_ignit_cogs`.
    pub ignit_cogs: u16,
    #[cfg(feature = "fuel_inject")]
    /// Смещение первого элемента `inj_timing[2]`.
    pub inj_timing: u16,
    #[cfg(feature = "fuel_inject")]
    /// Смещение первого элемента `inj_timing_crk[2]`.
    pub inj_timing_crk: u16,
    #[cfg(feature = "fuel_inject")]
    /// Смещение `inj_anglespec`.
    pub inj_anglespec: u16,
    #[cfg(feature = "fuel_inject")]
    /// Смещение первого элемента `inj_config[2]`.
    pub inj_config: u16,
}

/// Ошибка декодирования CKPS-подмножества из payload C `params_t`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CkpsParameterDecodeError {
    /// Смещение поля выходит за границы переданного payload.
    OffsetOutOfRange {
        /// Смещение поля в payload.
        offset: u16,
        /// Требуемое число байт для данного поля.
        size: u16,
    },
    /// Смещение или размер записи переполнил адресный тип.
    AddressOverflow,
}

/// Полная конфигурация загрузки и декодирования CKPS-подмножества.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CkpsParameterLoadConfig {
    /// Смещение и размер C `params_t` внутри EEPROM.
    pub record: crate::parameter_store::ParameterRecordConfig,
    /// Смещения CKPS-полей внутри payload без CRC.
    pub offsets: CkpsParameterOffsets,
    /// Начальное число захватов до поиска синхронизации.
    pub skip_teeth: u16,
}

/// Ошибка загрузки и декодирования CKPS-параметров.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CkpsParameterLoadError<E> {
    /// Ошибка чтения EEPROM или другого назначенного reader.
    Read(E),
    /// Ошибка записи параметров или CRC.
    Record(crate::parameter_store::ParameterRecordError),
    /// Смещение записи или размер буфера вышли за допустимые границы.
    AddressOrBuffer,
    /// Некорректное поле внутри валидного payload.
    Decode(CkpsParameterDecodeError),
}

/// Ошибка загрузки CKPS-параметров в верхнее состояние `EngineCore`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineCkpsLoadError<E> {
    /// Ошибка EEPROM reader или назначенного низкоуровневого источника.
    Load(CkpsParameterLoadError<E>),
    /// Валидный payload декодирован, но CKPS geometry отклонена проверкой.
    Parameter(CkpsParameterError),
}

/// Конфигурация startup-загрузки CKPS-параметров.
///
/// EEPROM и flash reserve имеют разные смещения записи, но одинаковый
/// `CkpsParameterOffsets` внутри payload. Размеры и адреса передаются явно:
/// они должны быть получены из одного сверенного C-профиля.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CkpsStartupLoadConfig {
    /// Конфигурация основной EEPROM-записи.
    pub eeprom_record: crate::parameter_store::ParameterRecordConfig,
    /// Конфигурация reserve-записи во flash.
    pub flash_record: crate::parameter_store::ParameterRecordConfig,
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
    pub source: crate::parameter_store::ParameterRecordSource,
    /// Декодированные и применённые настройки CKPS.
    pub settings: CkpsParameterSettings,
}

/// Ошибка startup-загрузки CKPS-параметров.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CkpsStartupLoadError<E> {
    /// Ошибка EEPROM/flash record, reader или CRC fallback.
    Fallback(crate::parameter_store::ParameterFallbackError<E>),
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

impl CkpsParameterSettings {
    /// Загружает и декодирует CKPS-параметры через назначенный reader.
    ///
    /// Reader получает абсолютный EEPROM address и должен вернуть байт;
    /// загрузчик читает только явный `record_size`, проверяет trailing CRC,
    /// затем декодирует CKPS payload. Настройки не применяются к движку.
    pub fn load<E, F>(
        config: CkpsParameterLoadConfig,
        record: &mut [u8],
        read_byte: F,
    ) -> Result<Self, CkpsParameterLoadError<E>>
    where
        F: FnMut(u16) -> Result<u8, E>,
    {
        let payload =
            crate::parameter_store::load_parameter_record(config.record, record, read_byte)
                .map_err(|error| match error {
                    crate::parameter_store::ParameterLoadError::Read(error) => {
                        CkpsParameterLoadError::Read(error)
                    }
                    crate::parameter_store::ParameterLoadError::Record(error) => {
                        CkpsParameterLoadError::Record(error)
                    }
                    crate::parameter_store::ParameterLoadError::AddressOverflow
                    | crate::parameter_store::ParameterLoadError::BufferTooSmall => {
                        CkpsParameterLoadError::AddressOrBuffer
                    }
                })?;

        Self::decode(payload, config.offsets, config.skip_teeth)
            .map_err(CkpsParameterLoadError::Decode)
    }

    /// Декодирует CKPS-поля из уже валидированного payload C `params_t`.
    ///
    /// AVR/C `uint16_t` и `int16_t` читаются в little-endian порядке. Payload
    /// должен быть полезной частью записи без завершающего двухбайтового CRC.
    /// `skip_teeth` задаётся отдельно, поскольку исходный C не хранит это поле
    /// как параметр `params_t`: для стандартного алгоритма это начальный захват,
    /// а точное значение должен подтвердить исходный C-код/build.
    pub fn decode(
        payload: &[u8],
        offsets: CkpsParameterOffsets,
        skip_teeth: u16,
    ) -> Result<Self, CkpsParameterDecodeError> {
        let wheel_teeth = read_u8(payload, offsets.cogs_num)?;
        let missing_teeth = read_u8(payload, offsets.miss_num)?;
        let missing_threshold_factor = read_u16(payload, offsets.mttf)?;
        let channel_count = read_u8(payload, offsets.engine_cyl)?;
        let base_tdc_cog = read_u8(payload, offsets.cogs_btdc)?;
        let ignition_cogs = read_u8(payload, offsets.ignit_cogs)?;

        #[cfg(feature = "fuel_inject")]
        let injection_timing_running_x16 = [
            read_i16(payload, offsets.inj_timing)?,
            read_i16(payload, offsets.inj_timing + 2)?,
        ];
        #[cfg(feature = "fuel_inject")]
        let injection_timing_cranking_x16 = [
            read_i16(payload, offsets.inj_timing_crk)?,
            read_i16(payload, offsets.inj_timing_crk + 2)?,
        ];
        #[cfg(feature = "fuel_inject")]
        let injection_angle_spec = read_u8(payload, offsets.inj_anglespec)?;
        #[cfg(feature = "fuel_inject")]
        let injection_config = [
            read_u8(payload, offsets.inj_config)?,
            read_u8(payload, offsets.inj_config + 1)?,
        ];

        Ok(Self {
            wheel_teeth,
            missing_teeth,
            skip_teeth,
            missing_threshold_factor,
            channel_count,
            base_tdc_cog,
            ignition_cogs,
            #[cfg(feature = "fuel_inject")]
            injection_timing_running_x16,
            #[cfg(feature = "fuel_inject")]
            injection_timing_cranking_x16,
            #[cfg(feature = "fuel_inject")]
            injection_angle_spec,
            #[cfg(feature = "fuel_inject")]
            injection_config,
        })
    }
}

fn read_u8(payload: &[u8], offset: u16) -> Result<u8, CkpsParameterDecodeError> {
    let index = usize::from(offset);
    payload
        .get(index)
        .copied()
        .ok_or(CkpsParameterDecodeError::OffsetOutOfRange { offset, size: 1 })
}

fn read_u16(payload: &[u8], offset: u16) -> Result<u16, CkpsParameterDecodeError> {
    let index = usize::from(offset);
    let bytes = payload
        .get(
            index
                ..index
                    .checked_add(2)
                    .ok_or(CkpsParameterDecodeError::AddressOverflow)?,
        )
        .ok_or(CkpsParameterDecodeError::OffsetOutOfRange { offset, size: 2 })?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}

#[cfg(feature = "fuel_inject")]
fn read_i16(payload: &[u8], offset: u16) -> Result<i16, CkpsParameterDecodeError> {
    Ok(read_u16(payload, offset)? as i16)
}

impl CkpsParameterSettings {
    /// Проверяет геометрию и переводит её в конфигурацию декодера CKPS.
    pub fn ckps_config(&self) -> Result<CkpsConfig, CkpsParameterError> {
        let wheel_teeth = u16::from(self.wheel_teeth);
        if WheelTiming::new(wheel_teeth).is_none() {
            return Err(CkpsParameterError::UnsupportedWheelGeometry);
        }
        if u16::from(self.missing_teeth) >= wheel_teeth {
            return Err(CkpsParameterError::MissingTeethOutOfRange);
        }
        Ok(CkpsConfig {
            wheel_teeth,
            missing_teeth: self.missing_teeth,
            skip_teeth: self.skip_teeth,
            missing_threshold_factor: self.missing_threshold_factor,
            ignition_cogs: self.ignition_cogs,
        })
    }

    fn checked_channel_layout(&self) -> Result<(WheelTiming, u16, u16, u32), CkpsParameterError> {
        let config = self.ckps_config()?;
        if self.channel_count == 0 || self.channel_count > MAX_CKPS_CHANNELS {
            return Err(CkpsParameterError::ChannelCountOutOfRange);
        }
        let total_cogs = config.wheel_teeth.saturating_mul(2);
        if u16::from(self.base_tdc_cog) > total_cogs {
            return Err(CkpsParameterError::BaseTdcCogOutOfRange);
        }
        let timing = WheelTiming::new(config.wheel_teeth)
            .ok_or(CkpsParameterError::UnsupportedWheelGeometry)?;
        let base_tdc_cog = timing.normalize_tooth(i32::from(self.base_tdc_cog));
        let cogs_per_channel_q8 = (u32::from(total_cogs) << 8) / u32::from(self.channel_count);
        Ok((timing, total_cogs, base_tdc_cog, cogs_per_channel_q8))
    }

    /// Строит расписание зажигания для одного логического канала.
    ///
    /// `channel` — индекс от нуля; `dwell_ticks` и `dead_time_ticks` — длительности
    /// в тактах Timer1. TDC канала вычисляется по дробному шагу Q8 исходного C.
    pub fn ignition_schedule_for_channel(
        &self,
        channel: u8,
        dwell_ticks: u16,
        dead_time_ticks: u16,
    ) -> Result<IgnitionScheduleConfig, CkpsParameterError> {
        let (timing, _, base_tdc_cog, cogs_per_channel_q8) = self.checked_channel_layout()?;
        if channel >= self.channel_count {
            return Err(CkpsParameterError::ChannelIndexOutOfRange);
        }
        let channel_offset = ((u32::from(channel) * cogs_per_channel_q8) >> 8) as i32;
        let tdc_cog = timing.normalize_tooth(i32::from(base_tdc_cog) + channel_offset);
        Ok(IgnitionScheduleConfig {
            tdc_cog,
            channel,
            channel_count: self.channel_count,
            dwell_ticks,
            dead_time_ticks,
        })
    }

    #[cfg(feature = "fuel_inject")]
    /// Строит расписание впрыска из соответствующей пары C-параметров.
    ///
    /// `fuel` выбирает бензиновую/газовую пару; `operation` выбирает углы для
    /// прокрутки или установившейся работы; `pulse_width_ticks` — текущая
    /// длительность импульса Timer1, вычисленная топливным регулятором.
    pub fn injection_schedule(
        &self,
        fuel: InjectionFuel,
        operation: InjectionOperation,
        pulse_width_ticks: u16,
    ) -> Result<InjectionScheduleConfig, CkpsParameterError> {
        let (_, _, base_tdc_cog, _) = self.checked_channel_layout()?;
        let raw_phase_x16 = match operation {
            InjectionOperation::Cranking => self.injection_timing_cranking_x16[fuel.index()],
            InjectionOperation::Running => self.injection_timing_running_x16[fuel.index()],
        };
        let full_cycle_x16 = (720 * ANGLE_MULTIPLIER / 2) as i16;
        let wrapped_phase_x16 = if raw_phase_x16 > full_cycle_x16 {
            raw_phase_x16 - full_cycle_x16
        } else {
            raw_phase_x16
        };
        let phase = wrapped_phase_x16
            .checked_mul(2)
            .ok_or(CkpsParameterError::InjectionPhaseOutOfRange)?;

        let mode_shift = fuel.index() * 4;
        let mode = (self.injection_angle_spec >> mode_shift) & 0x0f;
        let pulse_reference = match mode {
            0 => InjectionPulseReference::Begin,
            1 => InjectionPulseReference::Middle,
            2 => InjectionPulseReference::End,
            _ => return Err(CkpsParameterError::InvalidInjectionAngleMode),
        };

        Ok(InjectionScheduleConfig {
            phase,
            pulse_width_ticks,
            pulse_reference,
            base_tdc_cog,
            channel_count: self.channel_count,
        })
    }

    #[cfg(feature = "fuel_inject")]
    /// Декодирует конфигурацию впрыска для бензина или газа.
    ///
    /// Старшая тетрада C `inj_config` задаёт режим, младшая — число впрысков
    /// за цикл. Для банковых и последовательных режимов число впрысков и
    /// число каналов проверяются по совместимости с исходной логикой injector.
    pub fn injection_config(
        &self,
        fuel: InjectionFuel,
    ) -> Result<InjectionConfigSettings, CkpsParameterError> {
        let raw = self.injection_config[fuel.index()];
        let mode_value = raw >> 4;
        let mode = InjectionConfigMode::from_nibble(mode_value)
            .ok_or(CkpsParameterError::InvalidInjectionConfigMode)?;
        let squirts = raw & 0xf;
        if squirts == 0 || u16::from(squirts) > u16::from(self.channel_count) {
            return Err(CkpsParameterError::InvalidSquirtCount);
        }

        match mode {
            InjectionConfigMode::TwoBankAlternating
            | InjectionConfigMode::SemiSequential
            | InjectionConfigMode::SemiSequentialSeparate => {
                if self.channel_count % 2 != 0
                    || (mode == InjectionConfigMode::TwoBankAlternating && squirts % 2 != 0)
                {
                    return Err(CkpsParameterError::InvalidSquirtCount);
                }
            }
            InjectionConfigMode::FullSequential => {
                if squirts != self.channel_count {
                    return Err(CkpsParameterError::InvalidSquirtCount);
                }
            }
            InjectionConfigMode::ThrottleBody | InjectionConfigMode::Simultaneous => {}
        }

        Ok(InjectionConfigSettings {
            mode,
            squirts_per_cycle: squirts,
        })
    }
}

#[cfg(feature = "fuel_inject")]
/// Выбор набора топливных углов из C-массивов `inj_timing[2]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InjectionFuel {
    /// Нулевой индекс C-массива — бензин.
    Petrol,
    /// Первый индекс C-массива — газ.
    Gas,
}

#[cfg(feature = "fuel_inject")]
impl InjectionFuel {
    const fn index(self) -> usize {
        match self {
            Self::Petrol => 0,
            Self::Gas => 1,
        }
    }
}

#[cfg(feature = "fuel_inject")]
/// Выбор набора углов для прокрутки или обычной работы двигателя.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InjectionOperation {
    /// Использовать C-параметр `inj_timing_crk`.
    Cranking,
    /// Использовать C-параметр `inj_timing`.
    Running,
}

/// Запрос на одновременное применение CKPS geometry и angular schedules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CkpsScheduleApplication {
    /// Проверенный набор геометрии и параметров импульсов.
    pub settings: CkpsParameterSettings,
    /// Длительность dwell в тактах Timer1 для всех ignition каналов.
    pub dwell_ticks: u16,
    /// Защитная задержка dwell в тактах Timer1.
    pub dead_time_ticks: u16,
    /// Канал зажигания, для которого строится typed schedule.
    pub ignition_channel: u8,
    /// Известный период зуба для привязки середины/конца впрыска.
    pub period_curr: u16,
    #[cfg(feature = "fuel_inject")]
    /// Вид топлива для выбора углов и конфигурации впрыска.
    pub fuel: InjectionFuel,
    #[cfg(feature = "fuel_inject")]
    /// Режим угла впрыска: прокрутка или рабочий цикл.
    pub operation: InjectionOperation,
    #[cfg(feature = "fuel_inject")]
    /// Текущая ширина впрыска в тактах Timer1.
    pub pulse_width_ticks: u16,
}

/// Ошибка атомарного применения CKPS geometry и schedule snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CkpsScheduleApplicationError {
    /// Ошибка геометрии или параметров CKPS.
    Parameter(CkpsParameterError),
    /// Ошибка построения/применения schedule впрыска.
    #[cfg(feature = "fuel_inject")]
    Injection(InjectionScheduleError),
}

#[cfg(feature = "fuel_inject")]
/// Режим впрыска C `inj_config`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InjectionConfigMode {
    /// Центральный впрыск в дроссель или один общий канал.
    ThrottleBody,
    /// Одновременный портовый впрыск.
    Simultaneous,
    /// Поочередная работа двух банков.
    TwoBankAlternating,
    /// Полу последовательный впрыск.
    SemiSequential,
    /// Полностью последовательный впрыск.
    FullSequential,
    /// Полу последовательный впрыск с отдельными каналами.
    SemiSequentialSeparate,
}

#[cfg(feature = "fuel_inject")]
impl InjectionConfigMode {
    fn from_nibble(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::ThrottleBody),
            1 => Some(Self::Simultaneous),
            2 => Some(Self::TwoBankAlternating),
            3 => Some(Self::SemiSequential),
            4 => Some(Self::FullSequential),
            5 => Some(Self::SemiSequentialSeparate),
            _ => None,
        }
    }
}

#[cfg(feature = "fuel_inject")]
/// Типизированная конфигурация для одного вида топлива.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InjectionConfigSettings {
    /// Режим: центральный, одновременный, банковый или последовательный.
    pub mode: InjectionConfigMode,
    /// Число впрысков за цикл коленвала.
    pub squirts_per_cycle: u8,
}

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

/// Привязка заданного угла впрыска к выбранной точке импульса.
///
/// Для середины алгоритм вычитает половину длительности импульса из угла,
/// для конца — полную длительность; это оставляет рассчитанное событие на
/// начале импульса.
#[cfg(feature = "fuel_inject")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InjectionPulseReference {
    /// Заданный угол соответствует началу импульса.
    Begin,
    /// Заданный угол соответствует середине импульса.
    Middle,
    /// Заданный угол соответствует концу импульса.
    End,
}

/// Параметры расчёта угла и COMPB-событий впрыска.
#[cfg(feature = "fuel_inject")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InjectionScheduleConfig {
    /// Угол до ВМТ в единицах `ANGLE_MULTIPLIER` (32 единицы/градус); угол
    /// периодически нормализуется в диапазон полного цикла 720°.
    pub phase: i16,
    /// Текущая длительность импульса в тактах Timer1.
    pub pulse_width_ticks: u16,
    /// Какая точка импульса должна совпасть с заданным углом `phase`.
    pub pulse_reference: InjectionPulseReference,
    /// Номер зуба ВМТ первого канала в цикле 720°, нумерация с 1.
    pub base_tdc_cog: u16,
    /// Число каналов впрыска; допустимый диапазон — от 1 до 8.
    pub channel_count: u8,
}

/// Причина отказа при настройке расписания впрыска.
#[cfg(feature = "fuel_inject")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InjectionScheduleError {
    /// Геометрия колеса не поддерживается угловым планировщиком.
    InvalidWheelGeometry,
    /// Номер базовой ВМТ не входит в диапазон зубьев цикла 720°.
    InvalidBaseTdcCog,
    /// Число каналов равно нулю или превышает поддерживаемый максимум.
    InvalidChannelCount,
    /// Для поправки середины/конца импульса ещё нет измеренного периода зуба.
    PeriodUnavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlannedTimerEvent {
    /// Временная метка обработанного зуба Timer1, от которой отсчитывается задержка.
    pub timer_now: u16,
    /// Задержка до события в тактах Timer1.
    pub delay_ticks: u16,
    /// Нулевой индекс логического канала события.
    pub channel: u8,
    /// Тип события; физический вывод этим планировщиком не переключается.
    pub action: IgnitionAction,
}

pub struct CkpsState {
    /// Геометрия колеса и параметры обнаружения опорного пропуска.
    pub config: CkpsConfig,
    /// Признак того, что опорный пропуск колеса уже распознан.
    pub synchronized: bool,
    /// Текущее состояние поиска синхронизации CKPS.
    pub starting_mode: u8,
    /// Номер зуба в цикле 720°, начиная с единицы после синхронизации.
    pub cog: u16,
    /// Номер зуба в пределах одного оборота коленвала.
    pub cog360: u16,
    /// Длительность последнего интервала между захватами, в тактах Timer1.
    pub period_curr: u16,
    /// Длительность предыдущего нормального интервала, в тактах Timer1.
    pub period_prev: u16,
    /// Предыдущее 16-битное значение регистра захвата ICR1.
    pub icr_prev: u16,
    /// Признак ожидающего события синхронизации рабочего цикла.
    pub stroke_event_pending: bool,
    /// Зафиксированная ошибка геометрии или положения опорного пропуска.
    pub error: bool,
    /// Остаток угла от фиксирующего зуба, в единицах `ANGLE_MULTIPLIER`.
    pub current_angle: u16,
    /// Зафиксированный угол опережения, в единицах `ANGLE_MULTIPLIER`.
    pub advance_angle: i16,
    advance_angle_buffered: i16,
    pub ignition_enabled: bool,
    ignition_schedule: Option<IgnitionScheduleConfig>,
    #[cfg(feature = "fuel_inject")]
    injection_schedule: Option<InjectionScheduleConfig>,
    /// Новые углы, которые будут применены при синхронизации расписания.
    #[cfg(feature = "fuel_inject")]
    injection_angles: [u16; MAX_INJECTION_CHANNELS],
    /// Согласованный снимок углов, используемый tooth-планировщиком.
    #[cfg(feature = "fuel_inject")]
    injection_angles_safe: [u16; MAX_INJECTION_CHANNELS],
    /// Защита от повторной постановки события в течение четырёх зубьев.
    #[cfg(feature = "fuel_inject")]
    injection_skip_teeth: [u8; MAX_INJECTION_CHANNELS],
    spark_pending: bool,
    dwell_pending: bool,
    dwell_blocked: bool,
    planned_events: [Option<PlannedTimerEvent>; 6],
    planned_head: usize,
    planned_tail: usize,
    planned_len: usize,
    schedule_failed: bool,
}

impl CkpsState {
    /// Создаёт начальное состояние декодера CKPS с заданной геометрией колеса.
    ///
    /// `config` задаёт число зубьев, пропуски и порог синхронизации.
    pub const fn new(config: CkpsConfig) -> Self {
        Self {
            config,
            synchronized: false,
            starting_mode: 0,
            cog: 0,
            cog360: 0,
            period_curr: 0,
            period_prev: 0,
            icr_prev: 0,
            stroke_event_pending: false,
            error: false,
            current_angle: 0,
            advance_angle: 0,
            advance_angle_buffered: 0,
            ignition_enabled: true,
            ignition_schedule: None,
            #[cfg(feature = "fuel_inject")]
            injection_schedule: None,
            #[cfg(feature = "fuel_inject")]
            injection_angles: [0; MAX_INJECTION_CHANNELS],
            #[cfg(feature = "fuel_inject")]
            injection_angles_safe: [0; MAX_INJECTION_CHANNELS],
            #[cfg(feature = "fuel_inject")]
            injection_skip_teeth: [0; MAX_INJECTION_CHANNELS],
            spark_pending: false,
            dwell_pending: false,
            dwell_blocked: false,
            planned_events: [None; 6],
            planned_head: 0,
            planned_tail: 0,
            planned_len: 0,
            schedule_failed: false,
        }
    }

    pub fn reset(&mut self) {
        self.synchronized = false;
        self.starting_mode = 0;
        self.cog = 0;
        self.cog360 = 0;
        self.period_curr = 0;
        self.period_prev = 0;
        self.stroke_event_pending = false;
        self.error = false;
        self.current_angle = 0;
        self.advance_angle = 0;
        self.advance_angle_buffered = 0;
        self.ignition_enabled = true;
        self.spark_pending = false;
        self.dwell_pending = false;
        self.dwell_blocked = false;
        self.planned_events = [None; 6];
        self.planned_head = 0;
        self.planned_tail = 0;
        self.planned_len = 0;
        self.schedule_failed = false;
        #[cfg(feature = "fuel_inject")]
        {
            self.injection_angles_safe = self.injection_angles;
            self.injection_skip_teeth = [0; MAX_INJECTION_CHANNELS];
        }
    }

    /// Атомарно применяет валидированный набор CKPS-настроек к декодеру.
    ///
    /// Сначала строится и проверяется `CkpsConfig`; только после успешной
    /// проверки заменяется текущее состояние и очищаются существующие
    /// ignition/injection расписания. Синхронизация и счётчики захвата сбрасываются,
    /// чтобы уже собранные зубья не смешались с новой геометрией.
    pub fn apply_parameter_settings(
        &mut self,
        settings: CkpsParameterSettings,
    ) -> Result<(), CkpsParameterError> {
        let config = settings.ckps_config()?;
        self.config = config;
        self.reset();
        self.ignition_schedule = None;
        #[cfg(feature = "fuel_inject")]
        {
            self.injection_schedule = None;
            self.injection_angles = [0; MAX_INJECTION_CHANNELS];
            self.injection_angles_safe = [0; MAX_INJECTION_CHANNELS];
            self.injection_skip_teeth = [0; MAX_INJECTION_CHANNELS];
        }
        Ok(())
    }

    /// Атомарно применяет CKPS geometry и один набор angular schedules.
    ///
    /// Все параметры и schedule-конструкции проверяются до mutation state.
    /// При injection Middle/End известный период зуба обязателен в запросе.
    pub fn apply_schedule_application(
        &mut self,
        request: CkpsScheduleApplication,
    ) -> Result<(), CkpsScheduleApplicationError> {
        let config = request
            .settings
            .ckps_config()
            .map_err(CkpsScheduleApplicationError::Parameter)?;
        let ignition_schedule = request
            .settings
            .ignition_schedule_for_channel(
                request.ignition_channel,
                request.dwell_ticks,
                request.dead_time_ticks,
            )
            .map_err(CkpsScheduleApplicationError::Parameter)?;

        #[cfg(feature = "fuel_inject")]
        let injection_schedule = {
            request
                .settings
                .injection_config(request.fuel)
                .map_err(CkpsScheduleApplicationError::Parameter)?;
            request
                .settings
                .injection_schedule(request.fuel, request.operation, request.pulse_width_ticks)
                .map_err(CkpsScheduleApplicationError::Parameter)?
        };

        self.config = config;
        self.reset();
        self.period_curr = request.period_curr;
        self.period_prev = request.period_curr;
        self.ignition_schedule = Some(ignition_schedule);
        self.spark_pending = false;
        self.dwell_pending = false;
        self.dwell_blocked = false;
        self.planned_events = [None; 6];
        self.planned_head = 0;
        self.planned_tail = 0;
        self.planned_len = 0;
        self.schedule_failed = false;

        #[cfg(feature = "fuel_inject")]
        {
            if let Err(error) = self.configure_injection_schedule(injection_schedule) {
                self.apply_parameter_settings(request.settings)
                    .map_err(CkpsScheduleApplicationError::Parameter)?;
                return Err(CkpsScheduleApplicationError::Injection(error));
            }
        }

        Ok(())
    }

    fn gap_detected(&self) -> bool {
        if self.config.missing_teeth == 0 {
            return false;
        }
        let barrier = (u32::from(self.period_prev)
            .saturating_mul(u32::from(self.config.missing_threshold_factor))
            >> 8) as u16;
        self.period_curr > barrier
    }

    /// Обрабатывает сохранённую временную метку входного захвата Timer1.
    ///
    /// `capture` — значение ICR1 в тактах Timer1, а не время вызова main-loop.
    /// Возвращает `true`, если захват обработан после синхронизации; `false`
    /// означает, что декодер ещё собирает интервалы для поиска опорного зуба
    /// либо обнаружил некорректную геометрию колеса.
    pub fn on_capture(&mut self, capture: u16) -> bool {
        if WheelTiming::new(self.config.wheel_teeth).is_none()
            || u16::from(self.config.missing_teeth) >= self.config.wheel_teeth
        {
            self.error = true;
            self.schedule_failed = true;
            return false;
        }

        self.period_curr = capture.wrapping_sub(self.icr_prev);
        self.icr_prev = capture;

        if !self.synchronized {
            if self.starting_mode == 0 {
                self.starting_mode = 1;
            }
            if self.cog >= self.config.skip_teeth {
                if self.config.missing_teeth == 0
                    || (self.config.missing_teeth != 0 && self.gap_detected())
                {
                    self.synchronized = true;
                    self.starting_mode = 2;
                    self.cog = 1;
                    self.cog360 = 1;
                    self.stroke_event_pending = true;
                    self.period_curr = self.period_prev;
                    self.dwell_pending = self.ignition_schedule.is_some();
                    self.dwell_blocked = self
                        .ignition_schedule
                        .is_some_and(|schedule| schedule.channel_count == 1);
                    #[cfg(feature = "fuel_inject")]
                    self.sync_injection_angles();
                    self.process_ckps_tooth(1, capture);
                    self.cog = 2;
                    self.cog360 = 2;
                    self.period_prev = self.period_curr;
                    return true;
                }
            }
            self.cog = self.cog.wrapping_add(1);
            self.period_prev = self.period_curr;
            return false;
        }

        let gap_detected = self.gap_detected();
        if gap_detected {
            let normal_period = self.period_prev;
            self.period_curr = normal_period;
            for missing_index in 0..self.config.missing_teeth {
                let periods_back = u16::from(self.config.missing_teeth - missing_index);
                let synthetic_capture =
                    capture.wrapping_sub(normal_period.wrapping_mul(periods_back));
                self.process_ckps_tooth(self.cog, synthetic_capture);
                self.cog = self.cog.wrapping_add(1);
                self.cog360 = self.cog360.wrapping_add(1);
            }

            if self.cog360 != self.config.wheel_teeth.saturating_add(1) {
                self.error = true;
            }
            self.cog360 = 1;
            let total_cogs = self.config.wheel_teeth.saturating_mul(2);
            if self.cog == total_cogs.saturating_add(1) {
                self.cog = 1;
            }
            self.stroke_event_pending = true;
        }

        let processed_cog = self.cog;
        self.process_ckps_tooth(processed_cog, capture);
        self.cog = self.cog.wrapping_add(1);
        self.cog360 = self.cog360.wrapping_add(1);
        if self.config.missing_teeth == 0 && self.cog360 >= self.config.wheel_teeth {
            self.cog360 = 1;
            self.stroke_event_pending = true;
        }
        self.period_prev = self.period_curr;
        true
    }

    /// Обрабатывает штатный или восстановленный зуб и планирует события.
    ///
    /// `cog` — номер текущего зуба в цикле 720°; `timer_now` — временная метка
    /// этого зуба в Timer1, включая оценённое время восстановленного зуба.
    fn process_ckps_tooth(&mut self, cog: u16, timer_now: u16) {
        if self.schedule_failed {
            return;
        }
        let Some(wheel_timing) = WheelTiming::new(self.config.wheel_teeth) else {
            self.schedule_failed = true;
            return;
        };

        let degrees_per_cog = wheel_timing.degrees_per_tooth();
        if let Some(schedule) = self.ignition_schedule {
            const LATCH_ANGLE: u32 = 66 * ANGLE_MULTIPLIER;
            let latch_cogs =
                (LATCH_ANGLE + u32::from(degrees_per_cog) - 1) / u32::from(degrees_per_cog);
            let start_angle = (latch_cogs * u32::from(degrees_per_cog)) as u16;
            let total_cogs = i32::from(self.config.wheel_teeth) * 2;
            let latch_cog =
                (i32::from(schedule.tdc_cog) - latch_cogs as i32).rem_euclid(total_cogs);
            let latch_cog = if latch_cog == 0 {
                total_cogs as u16
            } else {
                latch_cog as u16
            };

            if cog == latch_cog {
                self.current_angle = start_angle;
                self.advance_angle = self.advance_angle_buffered;
                self.spark_pending = true;
            }

            let teeth_to_tdc =
                (i32::from(schedule.tdc_cog) - i32::from(cog)).rem_euclid(total_cogs);
            let teeth_to_tdc = if teeth_to_tdc == 0 {
                total_cogs
            } else {
                teeth_to_tdc
            };
            let angle_to_spark =
                teeth_to_tdc * i32::from(degrees_per_cog) - i32::from(self.advance_angle);

            if self.dwell_blocked && angle_to_spark > LATCH_ANGLE as i32 {
                self.dwell_blocked = false;
            }
            if self.dwell_pending && !self.dwell_blocked {
                if let Some(delay_ticks) = wheel_timing.dwell_delay(
                    angle_to_spark,
                    self.period_curr,
                    schedule.dwell_ticks,
                    schedule.dead_time_ticks,
                ) {
                    self.push_planned_event(PlannedTimerEvent {
                        timer_now,
                        channel: schedule.channel,
                        delay_ticks,
                        action: IgnitionAction::DwellStart,
                    });
                    self.dwell_pending = false;
                }
            }

            if self.spark_pending {
                let spark_diff = self.current_angle.wrapping_sub(self.advance_angle as u16);
                if spark_diff <= degrees_per_cog.saturating_mul(2) {
                    if let Some(delay_ticks) =
                        wheel_timing.spark_delay(spark_diff, self.period_curr)
                    {
                        self.push_planned_event(PlannedTimerEvent {
                            timer_now,
                            delay_ticks,
                            channel: schedule.channel,
                            action: IgnitionAction::Spark,
                        });
                        self.spark_pending = false;
                        self.dwell_pending = true;
                    } else {
                        self.schedule_failed = true;
                        self.spark_pending = false;
                    }
                }
            }

            self.current_angle = self.current_angle.wrapping_sub(degrees_per_cog);
        }

        #[cfg(feature = "fuel_inject")]
        self.process_injection_tooth(cog, timer_now, wheel_timing);
    }

    #[cfg(feature = "fuel_inject")]
    /// Проверяет один зуб для каждого канала и при необходимости ставит COMPB-событие.
    ///
    /// `cog` — номер зуба в цикле 720°; `timer_now` — временная метка его захвата;
    /// `timing` содержит фиксированную геометрию колеса и обратный коэффициент.
    fn process_injection_tooth(&mut self, cog: u16, timer_now: u16, timing: WheelTiming) {
        let Some(schedule) = self.injection_schedule else {
            return;
        };
        let degrees_per_cog = timing.degrees_per_tooth();

        for channel in 0..usize::from(schedule.channel_count) {
            if self.injection_skip_teeth[channel] != 0 {
                self.injection_skip_teeth[channel] -= 1;
                continue;
            }

            let angle_at_tooth = i32::from(cog) * i32::from(degrees_per_cog);
            let angle_to_injection = (i32::from(self.injection_angles_safe[channel])
                - angle_at_tooth)
                .rem_euclid(FULL_CYCLE_ANGLE) as u16;
            if angle_to_injection > degrees_per_cog.saturating_mul(2) {
                continue;
            }

            let Some(delay_ticks) = timing.injection_delay(angle_to_injection, self.period_curr)
            else {
                self.mark_schedule_failed();
                return;
            };
            self.push_planned_event(PlannedTimerEvent {
                timer_now,
                delay_ticks,
                channel: channel as u8,
                action: IgnitionAction::InjectionStart,
            });
            if self.schedule_failed {
                return;
            }

            self.sync_injection_angles();
            self.injection_skip_teeth[channel] = INJECTION_SKIP_TEETH_AFTER_PLAN;
        }
    }

    #[cfg(feature = "fuel_inject")]
    fn sync_injection_angles(&mut self) {
        let Some(schedule) = self.injection_schedule else {
            return;
        };
        for channel in 0..usize::from(schedule.channel_count) {
            self.injection_angles_safe[channel] = self.injection_angles[channel];
        }
    }

    fn push_planned_event(&mut self, event: PlannedTimerEvent) {
        if self.schedule_failed {
            return;
        }
        if self.planned_len == self.planned_events.len() {
            self.mark_schedule_failed();
            return;
        }
        self.planned_events[self.planned_head] = Some(event);
        self.planned_head = (self.planned_head + 1) % self.planned_events.len();
        self.planned_len += 1;
    }

    pub fn take_stroke_event(&mut self) -> bool {
        core::mem::replace(&mut self.stroke_event_pending, false)
    }

    /// Сохраняет угол опережения для фиксации на следующем фиксирующем зубе.
    ///
    /// `angle` измеряется в единицах `ANGLE_MULTIPLIER` (32 единицы на градус).
    pub fn set_advance_angle(&mut self, angle: i16) {
        self.advance_angle_buffered = angle;
    }

    pub fn enable_ignition(&mut self, enabled: bool) {
        self.ignition_enabled = enabled;
    }

    /// Проверяет и включает планирование накопления катушки и искры без управления выводами.
    ///
    /// `schedule.tdc_cog` и `schedule.channel` задают точку ВМТ и логический
    /// канал; длительность накопления и защитная задержка задаются в тактах Timer1. Возвращает
    /// `false`, если номер зуба или канал не входят в допустимые границы.
    pub fn configure_ignition_schedule(&mut self, schedule: IgnitionScheduleConfig) -> bool {
        let total_cogs = self.config.wheel_teeth.saturating_mul(2);
        if schedule.tdc_cog == 0
            || schedule.tdc_cog > total_cogs
            || schedule.channel_count == 0
            || schedule.channel >= schedule.channel_count
        {
            return false;
        }

        self.ignition_schedule = Some(schedule);
        self.spark_pending = false;
        self.dwell_pending = false;
        self.dwell_blocked = false;
        self.planned_events = [None; 6];
        self.planned_head = 0;
        self.planned_tail = 0;
        self.planned_len = 0;
        self.schedule_failed = false;
        true
    }

    /// Настраивает углы начала впрыска для планировщика COMPB.
    ///
    /// `phase` — угол до ВМТ, умноженный на 32; `pulse_width_ticks` — длительность
    /// импульса в тактах Timer1; `base_tdc_cog` — зуб ВМТ первого канала в
    /// цикле 720°; `channel_count` — число каналов (от 1 до 8). Для режимов
    /// `Middle` и `End` нужен измеренный период зуба, чтобы перевести ширину
    /// импульса из времени в угол.
    #[cfg(feature = "fuel_inject")]
    pub fn configure_injection_schedule(
        &mut self,
        schedule: InjectionScheduleConfig,
    ) -> Result<(), InjectionScheduleError> {
        let total_cogs = self.config.wheel_teeth.saturating_mul(2);
        if schedule.base_tdc_cog == 0 || schedule.base_tdc_cog > total_cogs {
            return Err(InjectionScheduleError::InvalidBaseTdcCog);
        }
        if schedule.channel_count == 0
            || usize::from(schedule.channel_count) > MAX_INJECTION_CHANNELS
        {
            return Err(InjectionScheduleError::InvalidChannelCount);
        }

        let timing = WheelTiming::new(self.config.wheel_teeth)
            .ok_or(InjectionScheduleError::InvalidWheelGeometry)?;
        let mut phase = FULL_CYCLE_ANGLE - i32::from(schedule.phase);
        if schedule.pulse_reference != InjectionPulseReference::Begin {
            if self.period_curr == 0 {
                return Err(InjectionScheduleError::PeriodUnavailable);
            }
            let pulse_angle = (u32::from(schedule.pulse_width_ticks)
                * u32::from(timing.degrees_per_tooth())
                / u32::from(self.period_curr)) as i32;
            phase -= match schedule.pulse_reference {
                InjectionPulseReference::Begin => 0,
                InjectionPulseReference::Middle => pulse_angle >> 1,
                InjectionPulseReference::End => pulse_angle,
            };
        }
        let phase = phase.rem_euclid(FULL_CYCLE_ANGLE);
        // Сохраняем Q8-порядок C: дробная часть числа зубьев отбрасывается
        // только после умножения индекса канала на шаг между каналами.
        let cogs_per_channel_q8 = (u32::from(total_cogs) << 8) / u32::from(schedule.channel_count);

        self.injection_angles = [0; MAX_INJECTION_CHANNELS];
        for channel in 0..u32::from(schedule.channel_count) {
            let channel_offset = ((channel * cogs_per_channel_q8) >> 8) as i32;
            let tdc_cog = timing.normalize_tooth(i32::from(schedule.base_tdc_cog) + channel_offset);
            let angle = (i32::from(tdc_cog) * i32::from(timing.degrees_per_tooth()) + phase)
                .rem_euclid(FULL_CYCLE_ANGLE);
            self.injection_angles[channel as usize] = angle as u16;
        }
        self.injection_schedule = Some(schedule);
        if !self.synchronized {
            self.sync_injection_angles();
        }
        Ok(())
    }

    pub fn take_planned_timer_event(&mut self) -> Option<PlannedTimerEvent> {
        if self.planned_len == 0 {
            return None;
        }

        let event = self.planned_events[self.planned_tail].take();
        self.planned_tail = (self.planned_tail + 1) % self.planned_events.len();
        self.planned_len -= 1;
        event
    }

    pub const fn schedule_failed(&self) -> bool {
        self.schedule_failed
    }

    fn mark_schedule_failed(&mut self) {
        self.schedule_failed = true;
        self.planned_events = [None; 6];
        self.planned_head = 0;
        self.planned_tail = 0;
        self.planned_len = 0;
    }
}

pub struct EngineCore {
    pub mode: EngineMode,
    /// Диагностический статус startup-загрузки CKPS-параметров.
    pub ckps_startup_status: CkpsStartupStatus,
    /// Неприменённый policy snapshot; параметры не загружены.
    pub ckps_startup_policy: Option<CkpsStartupPolicySnapshot>,
    pub cog: u16,
    pub cog360: u8,
    pub stroke_event_pending: bool,
    pub rotation_timeout: TimerContext,
    pub ckps: CkpsState,
    pub start_rpm_threshold: u16,
    pub floodclear_allowed: bool,
    pub rpm: u16,
    pub throttle_open: bool,
    pub cog_changed_pending: bool,
    #[cfg(target_arch = "avr")]
    pending_timed_event: Option<IgnitionEvent>,
    #[cfg(not(target_arch = "avr"))]
    pub ignition_queue: IgnitionQueue<3>,
}

impl EngineCore {
    pub const fn new() -> Self {
        Self {
            mode: EngineMode::Start,
            ckps_startup_status: CkpsStartupStatus::NotAttempted,
            ckps_startup_policy: None,
            cog: 0,
            cog360: 0,
            stroke_event_pending: false,
            rotation_timeout: TimerContext::stopped(),
            ckps: CkpsState::new(CkpsConfig::default_missing_two()),
            start_rpm_threshold: 250,
            floodclear_allowed: true,
            rpm: 0,
            throttle_open: false,
            cog_changed_pending: false,
            #[cfg(target_arch = "avr")]
            pending_timed_event: None,
            #[cfg(not(target_arch = "avr"))]
            ignition_queue: IgnitionQueue::new(),
        }
    }

    /// Применяет проверенный набор CKPS-настроек ко всему декодеру двигателя.
    ///
    /// Метод сбрасывает синхронное состояние CKPS, не включает искру или впрыск
    /// и не изменяет физические выходы. Расписания должны быть настроены отдельно
    /// после успешного применения геометрии.
    pub fn apply_ckps_parameters(
        &mut self,
        settings: CkpsParameterSettings,
    ) -> Result<(), CkpsParameterError> {
        self.ckps.apply_parameter_settings(settings)
    }

    /// Устанавливает или обновляет диагностический status startup-loader.
    ///
    /// Метод не читает EEPROM/flash и не применяет параметры; он только
    /// фиксирует явную policy или исход завершённой/неудачной попытки.
    pub fn set_ckps_startup_status(&mut self, status: CkpsStartupStatus) {
        self.ckps_startup_status = status;
        if let CkpsStartupStatus::PolicyReady(policy) = status {
            self.ckps_startup_policy = Some(CkpsStartupPolicySnapshot { policy });
        } else {
            self.ckps_startup_policy = None;
        }
    }

    /// Однократно забирает неприкладной snapshot policy из EngineCore.
    ///
    /// Snapshot не содержит параметров или адресов и не запускает EEPROM/flash
    /// чтение. Повторный вызов до нового PolicyReady вернет None.
    pub fn take_ckps_startup_policy(&mut self) -> Option<CkpsStartupPolicySnapshot> {
        self.ckps_startup_policy.take()
    }

    /// Загружает и применяет только CKPS-подмножество параметров.
    ///
    /// Сначала выполняется CRC-загрузка и decode, затем геометрия валидируется
    /// через `apply_ckps_parameters`. При любой ошибке старое состояние CKPS
    /// не заменяется. Reader callback не должен использоваться в ISR: вызов
    /// блокирует EEPROM register access так же, как низкоуровневый read byte.
    pub fn load_ckps_parameters<E, F>(
        &mut self,
        config: CkpsParameterLoadConfig,
        record: &mut [u8],
        read_byte: F,
    ) -> Result<CkpsParameterSettings, EngineCkpsLoadError<E>>
    where
        F: FnMut(u16) -> Result<u8, E>,
    {
        let settings = CkpsParameterSettings::load(config, record, read_byte)
            .map_err(EngineCkpsLoadError::Load)?;
        self.apply_ckps_parameters(settings)
            .map_err(EngineCkpsLoadError::Parameter)?;
        Ok(settings)
    }

    /// Загружает CKPS-параметры из EEPROM с flash reserve fallback.
    ///
    /// Параметры не применяются до успешной проверки CRC обеих веток и
    /// `CkpsParameterSettings` geometry validation. Адреса и размеры record
    /// передаются явной startup-конфигурацией. `main.rs` не вызывает метод
    /// автоматически.
    pub fn load_startup_ckps_parameters<E, EepromRead, FlashRead>(
        &mut self,
        config: CkpsStartupLoadConfig,
        eeprom_record: &mut [u8],
        eeprom_read: EepromRead,
        flash_record: &mut [u8],
        mut flash_read: FlashRead,
    ) -> Result<CkpsStartupLoadResult, CkpsStartupLoadError<E>>
    where
        EepromRead: FnMut(u16) -> Result<u8, E>,
        FlashRead: FnMut(u32) -> Result<u8, E>,
    {
        let (payload, source) = match config.source_policy {
            CkpsStartupSourcePolicy::EepromOnly => {
                let payload = crate::parameter_store::load_parameter_record(
                    config.eeprom_record,
                    eeprom_record,
                    eeprom_read,
                )
                .map_err(|error| {
                    self.set_ckps_startup_status(CkpsStartupStatus::Failed);
                    CkpsStartupLoadError::Fallback(match error {
                        crate::parameter_store::ParameterLoadError::Read(error) => {
                            crate::parameter_store::ParameterFallbackError::EepromRead(error)
                        }
                        crate::parameter_store::ParameterLoadError::AddressOverflow
                        | crate::parameter_store::ParameterLoadError::BufferTooSmall => {
                            crate::parameter_store::ParameterFallbackError::EepromAddressOrBuffer
                        }
                        crate::parameter_store::ParameterLoadError::Record(error) => {
                            crate::parameter_store::ParameterFallbackError::EepromRecord(error)
                        }
                    })
                })?;
                (
                    payload,
                    crate::parameter_store::ParameterRecordSource::Eeprom,
                )
            }
            CkpsStartupSourcePolicy::FlashReserveOnly => {
                let mut flash_read = flash_read;
                let payload = crate::parameter_store::load_parameter_record(
                    config.flash_record,
                    flash_record,
                    |address| flash_read(u32::from(address)),
                )
                .map_err(|error| {
                    self.set_ckps_startup_status(CkpsStartupStatus::Failed);
                    CkpsStartupLoadError::Fallback(match error {
                        crate::parameter_store::ParameterLoadError::Read(error) => {
                            crate::parameter_store::ParameterFallbackError::FlashRead(error)
                        }
                        crate::parameter_store::ParameterLoadError::AddressOverflow
                        | crate::parameter_store::ParameterLoadError::BufferTooSmall => {
                            crate::parameter_store::ParameterFallbackError::FlashAddressOrBuffer
                        }
                        crate::parameter_store::ParameterLoadError::Record(error) => {
                            crate::parameter_store::ParameterFallbackError::FlashRecord(error)
                        }
                    })
                })?;
                (
                    payload,
                    crate::parameter_store::ParameterRecordSource::FlashReserve,
                )
            }
            CkpsStartupSourcePolicy::EepromThenFlashReserve => {
                let loaded = crate::parameter_store::load_parameter_record_with_fallback(
                    config.eeprom_record,
                    eeprom_record,
                    eeprom_read,
                    config.flash_record,
                    flash_record,
                    |address| flash_read(u32::from(address)),
                )
                .map_err(|error| {
                    self.set_ckps_startup_status(CkpsStartupStatus::Failed);
                    CkpsStartupLoadError::Fallback(error)
                })?;
                (loaded.payload, loaded.source)
            }
        };

        let settings = CkpsParameterSettings::decode(payload, config.offsets, config.skip_teeth)
            .map_err(|error| {
                self.set_ckps_startup_status(CkpsStartupStatus::Failed);
                CkpsStartupLoadError::Decode(error)
            })?;
        self.apply_ckps_parameters(settings).map_err(|error| {
            self.set_ckps_startup_status(CkpsStartupStatus::Failed);
            CkpsStartupLoadError::Parameter(error)
        })?;

        self.set_ckps_startup_status(CkpsStartupStatus::Applied(source));
        Ok(CkpsStartupLoadResult { source, settings })
    }

    /// Использует однократно взятый jumper snapshot для явной startup-загрузки.
    ///
    /// Policy snapshot сверяется с `CkpsStartupLoadConfig.source_policy`
    /// до первого callback чтения. Несовпадение не читает EEPROM/flash,
    /// устанавливает `Failed` и сохраняет старое CKPS-состояние.
    pub fn load_startup_ckps_parameters_from_snapshot<E, EepromRead, FlashRead>(
        &mut self,
        snapshot: CkpsStartupPolicySnapshot,
        config: CkpsStartupLoadConfig,
        eeprom_record: &mut [u8],
        eeprom_read: EepromRead,
        flash_record: &mut [u8],
        flash_read: FlashRead,
    ) -> Result<CkpsStartupLoadResult, CkpsStartupPolicyLoadError<E>>
    where
        EepromRead: FnMut(u16) -> Result<u8, E>,
        FlashRead: FnMut(u32) -> Result<u8, E>,
    {
        if snapshot.policy != config.source_policy {
            self.set_ckps_startup_status(CkpsStartupStatus::Failed);
            return Err(CkpsStartupPolicyLoadError::PolicyMismatch {
                snapshot: snapshot.policy,
                configured: config.source_policy,
            });
        }

        self.load_startup_ckps_parameters(
            config,
            eeprom_record,
            eeprom_read,
            flash_record,
            flash_read,
        )
        .map_err(CkpsStartupPolicyLoadError::Load)
    }

    /// Атомарно применяет geometry и schedule snapshot к CKPS state.
    pub fn apply_ckps_schedule(
        &mut self,
        request: CkpsScheduleApplication,
    ) -> Result<(), CkpsScheduleApplicationError> {
        self.ckps.apply_schedule_application(request)
    }

    pub fn cog_changed(&mut self) {
        self.cog = self.cog.wrapping_add(1);
        self.cog360 = self.cog360.wrapping_add(1);
        self.stroke_event_pending = self.cog360 >= 1;
        self.rotation_timeout.set(20);
        self.cog_changed_pending = true;
    }

    pub fn take_stroke_event(&mut self) -> bool {
        core::mem::replace(&mut self.stroke_event_pending, false)
    }

    pub fn update_state_machine(&mut self) {
        match self.mode {
            EngineMode::Start => {
                if self.rpm > self.start_rpm_threshold && self.floodclear_allowed {
                    self.mode = EngineMode::Idle;
                }
            }
            EngineMode::Idle => {
                if self.throttle_open {
                    self.mode = EngineMode::Work;
                }
            }
            EngineMode::Work => {
                if !self.throttle_open {
                    self.mode = EngineMode::Idle;
                }
            }
        }
    }

    /// Добавляет заранее рассчитанное событие искры в очередь Timer1.
    ///
    /// `timer_now` — временная метка Timer1, `angle_to_spark` — остаток угла в
    /// единицах `ANGLE_MULTIPLIER`, `period_ticks` — длительность зуба в
    /// тактах Timer1, `channel` — нулевой индекс логического канала.
    pub fn schedule_spark(
        &mut self,
        timer_now: u16,
        angle_to_spark: u16,
        period_ticks: u16,
        channel: u8,
    ) -> Result<Option<u16>, QueueFull> {
        let Some(timing) = WheelTiming::new(self.ckps.config.wheel_teeth) else {
            return Ok(None);
        };
        let Some(delay) = timing.spark_delay(angle_to_spark, period_ticks) else {
            return Ok(None);
        };
        #[cfg(not(target_arch = "avr"))]
        self.ignition_queue
            .push_after(timer_now, delay, channel, IgnitionAction::Spark)?;
        #[cfg(target_arch = "avr")]
        crate::timing::enqueue_ignition(timer_now, delay, channel, IgnitionAction::Spark)?;
        Ok(Some(delay))
    }

    /// Добавляет заранее рассчитанное начало накопления катушки в очередь Timer1.
    ///
    /// `angle_to_spark` измеряется в единицах `ANGLE_MULTIPLIER`;
    /// `period_ticks`, `dwell_ticks` и `dead_time_ticks` — такты Timer1;
    /// `channel` — нулевой индекс логического канала.
    pub fn schedule_dwell(
        &mut self,
        timer_now: u16,
        angle_to_spark: i32,
        period_ticks: u16,
        dwell_ticks: u16,
        dead_time_ticks: u16,
        channel: u8,
    ) -> Result<Option<u16>, QueueFull> {
        let Some(timing) = WheelTiming::new(self.ckps.config.wheel_teeth) else {
            return Ok(None);
        };
        let Some(delay) =
            timing.dwell_delay(angle_to_spark, period_ticks, dwell_ticks, dead_time_ticks)
        else {
            return Ok(None);
        };
        #[cfg(not(target_arch = "avr"))]
        self.ignition_queue
            .push_after(timer_now, delay, channel, IgnitionAction::DwellStart)?;
        #[cfg(target_arch = "avr")]
        crate::timing::enqueue_ignition(timer_now, delay, channel, IgnitionAction::DwellStart)?;
        Ok(Some(delay))
    }

    fn process_ckps_capture(&mut self, capture: u16) {
        let _ = self.ckps.on_capture(capture);
        while let Some(event) = self.ckps.take_planned_timer_event() {
            let result = self.enqueue_planned_event(event);
            if result.is_err() {
                self.ckps.mark_schedule_failed();
                break;
            }
        }
    }

    fn enqueue_planned_event(&mut self, event: PlannedTimerEvent) -> Result<(), QueueFull> {
        #[cfg(not(target_arch = "avr"))]
        self.ignition_queue.push_after(
            event.timer_now,
            event.delay_ticks,
            event.channel,
            event.action,
        )?;
        #[cfg(target_arch = "avr")]
        #[cfg(feature = "fuel_inject")]
        match event.action {
            IgnitionAction::InjectionStart => {
                crate::timing::enqueue_injection(event.timer_now, event.delay_ticks, event.channel)?
            }
            _ => crate::timing::enqueue_ignition(
                event.timer_now,
                event.delay_ticks,
                event.channel,
                event.action,
            )?,
        }
        #[cfg(all(target_arch = "avr", not(feature = "fuel_inject")))]
        crate::timing::enqueue_ignition(
            event.timer_now,
            event.delay_ticks,
            event.channel,
            event.action,
        )?;
        Ok(())
    }

    #[cfg(feature = "fuel_inject")]
    /// Добавляет уже рассчитанное событие начала впрыска в Timer1 очередь.
    ///
    /// `timer_now` — исходная временная метка Timer1, `delay_ticks` — задержка до
    /// COMPB-события в тактах, `channel` — нулевой индекс логического канала.
    /// Этот низкоуровневый метод не рассчитывает фазу и не управляет выводом.
    pub fn schedule_injection_compare(
        &mut self,
        timer_now: u16,
        delay_ticks: u16,
        channel: u8,
    ) -> Result<(), QueueFull> {
        #[cfg(not(target_arch = "avr"))]
        self.ignition_queue.push_after(
            timer_now,
            delay_ticks,
            channel,
            IgnitionAction::InjectionStart,
        )?;
        #[cfg(target_arch = "avr")]
        crate::timing::enqueue_injection(timer_now, delay_ticks, channel)?;
        Ok(())
    }

    #[cfg(target_arch = "avr")]
    pub fn poll_timed_event(&mut self) -> bool {
        if self.pending_timed_event.is_some() {
            return false;
        }
        self.pending_timed_event = crate::timing::pop_dispatched();
        self.pending_timed_event.is_some()
    }

    #[cfg(target_arch = "avr")]
    pub fn take_timed_event(&mut self) -> Option<IgnitionEvent> {
        self.pending_timed_event.take()
    }

    #[cfg(target_arch = "avr")]
    pub fn timed_event_overflowed(&self) -> bool {
        crate::timing::overflowed() || self.ckps.schedule_failed()
    }

    #[cfg(target_arch = "avr")]
    pub fn capture_overflowed(&self) -> bool {
        free(|cs| CKPS_CAPTURE_OVERFLOW.borrow(cs).get())
    }

    pub fn rotation_stopped(&mut self) -> bool {
        self.rotation_timeout.is_fired()
    }

    pub fn engine_stopped(&mut self) {
        self.mode = EngineMode::Start;
        self.cog = 0;
        self.cog360 = 0;
        self.rotation_timeout.set(20);
        self.ckps.reset();
        #[cfg(target_arch = "avr")]
        {
            self.pending_timed_event = None;
            clear_ckps_captures();
        }
        #[cfg(not(target_arch = "avr"))]
        self.ignition_queue.clear();
        #[cfg(target_arch = "avr")]
        crate::timing::clear_scheduled();
    }

    pub fn poll_cog_changed(&mut self) -> bool {
        #[cfg(not(target_arch = "avr"))]
        {
            false
        }

        #[cfg(target_arch = "avr")]
        {
            let (capture, overflowed) = free(|cs| {
                let overflowed = CKPS_CAPTURE_OVERFLOW.borrow(cs).get();
                let capture = if overflowed {
                    None
                } else {
                    CKPS_CAPTURES.borrow(cs).borrow_mut().pop()
                };
                (capture, overflowed)
            });
            if overflowed {
                self.ckps.enable_ignition(false);
                return false;
            }
            let Some(capture) = capture else {
                return false;
            };
            self.cog_changed();
            self.process_ckps_capture(capture);
            true
        }
    }
}

#[cfg(target_arch = "avr")]
fn timer1_registers() -> &'static avr_device::atmega1284p::tc1::RegisterBlock {
    unsafe { &*avr_device::atmega1284p::TC1::ptr() }
}

#[cfg(target_arch = "avr")]
fn clear_ckps_captures() {
    free(|cs| {
        CKPS_CAPTURES.borrow(cs).borrow_mut().clear();
        CKPS_CAPTURE_OVERFLOW.borrow(cs).set(false);
    });
}

#[cfg(target_arch = "avr")]
pub fn init_ckps_capture() {
    const ICNC1: u8 = 1 << 7;
    const ICES1: u8 = 1 << 6;
    const CS11: u8 = 1 << 1;
    const CS10: u8 = 1;
    const ICIE1: u8 = 1 << 5;

    timer1_registers()
        .tccr1a()
        .write(|writer| unsafe { writer.bits(0) });
    timer1_registers()
        .tccr1b()
        .write(|writer| unsafe { writer.bits(ICNC1 | ICES1 | CS11 | CS10) });
    timer1_registers()
        .timsk1()
        .modify(|reader, writer| unsafe { writer.bits(reader.bits() | ICIE1) });
}

#[cfg(target_arch = "avr")]
#[avr_device::interrupt(atmega1284p)]
fn TIMER1_CAPT() {
    let capture = timer1_registers().icr1().read().bits();
    free(|cs| {
        if CKPS_CAPTURES.borrow(cs).borrow_mut().push(capture).is_err() {
            CKPS_CAPTURE_OVERFLOW.borrow(cs).set(true);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_tracks_ckps_startup_status_without_loading_parameters() {
        let mut engine = EngineCore::new();
        assert_eq!(engine.ckps_startup_status, CkpsStartupStatus::NotAttempted);
        engine.set_ckps_startup_status(CkpsStartupStatus::PolicyReady(
            CkpsStartupSourcePolicy::EepromThenFlashReserve,
        ));
        assert_eq!(
            engine.ckps_startup_policy,
            Some(CkpsStartupPolicySnapshot {
                policy: CkpsStartupSourcePolicy::EepromThenFlashReserve,
            })
        );
        assert_eq!(
            engine.ckps_startup_status,
            CkpsStartupStatus::PolicyReady(CkpsStartupSourcePolicy::EepromThenFlashReserve)
        );
        engine.set_ckps_startup_status(CkpsStartupStatus::Failed);
        assert_eq!(engine.ckps_startup_status, CkpsStartupStatus::Failed);
        assert_eq!(engine.ckps_startup_policy, None);
        assert_eq!(engine.take_ckps_startup_policy(), None);
    }

    #[test]
    fn startup_policy_snapshot_is_single_consumer_handoff() {
        let mut engine = EngineCore::new();
        engine.set_ckps_startup_status(CkpsStartupStatus::PolicyReady(
            CkpsStartupSourcePolicy::FlashReserveOnly,
        ));

        let snapshot = engine.take_ckps_startup_policy().unwrap();
        assert_eq!(
            snapshot.validate(CkpsStartupSourcePolicy::FlashReserveOnly),
            Ok(())
        );
        assert_eq!(
            snapshot.validate(CkpsStartupSourcePolicy::EepromOnly),
            Err(CkpsStartupSourcePolicy::EepromOnly)
        );
        assert_eq!(engine.take_ckps_startup_policy(), None);
    }

    fn ckps_parameter_settings() -> CkpsParameterSettings {
        CkpsParameterSettings {
            wheel_teeth: 60,
            missing_teeth: 2,
            skip_teeth: 12,
            missing_threshold_factor: 640,
            ignition_cogs: 10,
            channel_count: 4,
            base_tdc_cog: 5,
            #[cfg(feature = "fuel_inject")]
            injection_timing_running_x16: [1_600, 12_800],
            #[cfg(feature = "fuel_inject")]
            injection_timing_cranking_x16: [3_200, 6_400],
            #[cfg(feature = "fuel_inject")]
            injection_angle_spec: 0x21,
            #[cfg(feature = "fuel_inject")]
            injection_config: [0x12, 0x12],
        }
    }

    #[cfg(feature = "fuel_inject")]
    fn ckps_parameter_offsets() -> CkpsParameterOffsets {
        CkpsParameterOffsets {
            cogs_btdc: 4,
            engine_cyl: 5,
            cogs_num: 6,
            miss_num: 7,
            mttf: 8,
            ignit_cogs: 3,
            inj_timing: 10,
            inj_timing_crk: 14,
            inj_anglespec: 18,
            inj_config: 19,
        }
    }

    #[cfg(not(feature = "fuel_inject"))]
    fn ckps_parameter_offsets() -> CkpsParameterOffsets {
        CkpsParameterOffsets {
            cogs_btdc: 4,
            engine_cyl: 5,
            cogs_num: 6,
            miss_num: 7,
            mttf: 8,
            ignit_cogs: 3,
        }
    }

    #[test]
    fn ckps_parameter_payload_decodes_little_endian_fields() {
        let mut payload = [0u8; 21];
        payload[3] = 10;
        payload[4] = 20;
        payload[5] = 4;
        payload[6] = 60;
        payload[7] = 2;
        payload[8..10].copy_from_slice(&640u16.to_le_bytes());
        #[cfg(feature = "fuel_inject")]
        {
            payload[10..12].copy_from_slice(&1600i16.to_le_bytes());
            payload[12..14].copy_from_slice(&12800i16.to_le_bytes());
            payload[14..16].copy_from_slice(&3200i16.to_le_bytes());
            payload[16..18].copy_from_slice(&6400i16.to_le_bytes());
            payload[18] = 0x21;
            payload[19] = 0x12;
            payload[20] = 0x12;
        }

        let settings =
            CkpsParameterSettings::decode(&payload, ckps_parameter_offsets(), 12).unwrap();
        assert_eq!(settings.base_tdc_cog, 20);
        assert_eq!(settings.channel_count, 4);
        assert_eq!(settings.wheel_teeth, 60);
        assert_eq!(settings.missing_teeth, 2);
        assert_eq!(settings.missing_threshold_factor, 640);
        assert_eq!(settings.ignition_cogs, 10);
        assert_eq!(settings.skip_teeth, 12);
        #[cfg(feature = "fuel_inject")]
        {
            assert_eq!(settings.injection_timing_running_x16, [1600, 12800]);
            assert_eq!(settings.injection_timing_cranking_x16, [3200, 6400]);
            assert_eq!(settings.injection_angle_spec, 0x21);
            assert_eq!(settings.injection_config, [0x12, 0x12]);
        }
    }

    #[test]
    fn ckps_parameter_payload_rejects_truncated_field() {
        let payload = [0u8; 9];
        let mut offsets = ckps_parameter_offsets();
        offsets.mttf = 8;
        assert_eq!(
            CkpsParameterSettings::decode(&payload, offsets, 12),
            Err(CkpsParameterDecodeError::OffsetOutOfRange { offset: 8, size: 2 })
        );
    }

    #[test]
    fn ckps_parameter_load_pipeline_loads_then_decodes_payload() {
        let offsets = ckps_parameter_offsets();
        let config = CkpsParameterLoadConfig {
            record: crate::parameter_store::ParameterRecordConfig {
                offset: 1,
                payload_size: 21,
            },
            offsets,
            skip_teeth: 12,
        };
        let mut source = [0u8; 23];
        let mut record = [0u8; 23];
        #[cfg(feature = "fuel_inject")]
        {
            source[3] = 10;
            source[4] = 20;
            source[5] = 4;
            source[6] = 60;
            source[7] = 2;
            source[8..10].copy_from_slice(&640u16.to_le_bytes());
            source[10..12].copy_from_slice(&1600i16.to_le_bytes());
            source[12..14].copy_from_slice(&12800i16.to_le_bytes());
            source[14..16].copy_from_slice(&3200i16.to_le_bytes());
            source[16..18].copy_from_slice(&6400i16.to_le_bytes());
            source[18] = 0x21;
            source[19] = 0x12;
            source[20] = 0x12;
        }
        #[cfg(not(feature = "fuel_inject"))]
        {
            source[3] = 10;
            source[4] = 20;
            source[5] = 4;
            source[6] = 60;
            source[7] = 2;
            source[8..10].copy_from_slice(&640u16.to_le_bytes());
        }
        let payload_len = config.record.payload_size as usize;
        let crc = crate::parameter_store::crc16(&source[..payload_len]);
        source[payload_len..payload_len + 2].copy_from_slice(&crc.to_le_bytes());

        let settings = CkpsParameterSettings::load(config, &mut record, |address| {
            let index = usize::from(address - 1);
            Ok::<u8, u8>(source[index])
        })
        .unwrap();
        assert_eq!(settings.wheel_teeth, 60);
        assert_eq!(settings.missing_teeth, 2);
        assert_eq!(settings.missing_threshold_factor, 640);
        assert_eq!(settings.ignition_cogs, 10);
    }

    #[test]
    fn engine_loads_ckps_parameters_only_after_successful_crc_and_validation() {
        let mut engine = EngineCore::new();
        engine.ckps.synchronized = true;
        let config = CkpsParameterLoadConfig {
            record: crate::parameter_store::ParameterRecordConfig {
                offset: 1,
                payload_size: 21,
            },
            offsets: ckps_parameter_offsets(),
            skip_teeth: 12,
        };
        let mut source = [0u8; 23];
        #[cfg(feature = "fuel_inject")]
        {
            source[3] = 10;
            source[4] = 20;
            source[5] = 4;
            source[6] = 60;
            source[7] = 2;
            source[8..10].copy_from_slice(&640u16.to_le_bytes());
            source[10..12].copy_from_slice(&1600i16.to_le_bytes());
            source[12..14].copy_from_slice(&12800i16.to_le_bytes());
            source[14..16].copy_from_slice(&3200i16.to_le_bytes());
            source[16..18].copy_from_slice(&6400i16.to_le_bytes());
            source[18] = 0x21;
            source[19] = 0x12;
            source[20] = 0x12;
        }
        #[cfg(not(feature = "fuel_inject"))]
        {
            source[3] = 10;
            source[4] = 20;
            source[5] = 4;
            source[6] = 60;
            source[7] = 2;
            source[8..10].copy_from_slice(&640u16.to_le_bytes());
        }
        let payload_len = config.record.payload_size as usize;
        let crc = crate::parameter_store::crc16(&source[..payload_len]);
        source[payload_len..payload_len + 2].copy_from_slice(&crc.to_le_bytes());
        let mut record = [0u8; 23];

        let settings = engine
            .load_ckps_parameters(config, &mut record, |address| {
                let index = usize::from(address - 1);
                Ok::<u8, u8>(source[index])
            })
            .unwrap();
        assert_eq!(settings.wheel_teeth, 60);
        assert_eq!(engine.ckps.config.wheel_teeth, 60);
        assert_eq!(engine.ckps.config.ignition_cogs, 10);
        assert!(!engine.ckps.synchronized);
    }

    #[test]
    fn startup_flash_only_policy_does_not_read_eeprom() {
        let mut engine = EngineCore::new();
        let mut flash = [0u8; 23];
        flash[3] = 10;
        flash[4] = 20;
        flash[5] = 4;
        flash[6] = 60;
        flash[7] = 2;
        flash[8..10].copy_from_slice(&640u16.to_le_bytes());
        #[cfg(feature = "fuel_inject")]
        {
            flash[10..12].copy_from_slice(&1600i16.to_le_bytes());
            flash[12..14].copy_from_slice(&12800i16.to_le_bytes());
            flash[14..16].copy_from_slice(&3200i16.to_le_bytes());
            flash[16..18].copy_from_slice(&6400i16.to_le_bytes());
            flash[18] = 0x21;
            flash[19] = 0x12;
            flash[20] = 0x12;
        }
        let crc = crate::parameter_store::crc16(&flash[..21]);
        flash[21..23].copy_from_slice(&crc.to_le_bytes());

        let config = CkpsStartupLoadConfig {
            eeprom_record: crate::parameter_store::ParameterRecordConfig {
                offset: 1,
                payload_size: 21,
            },
            flash_record: crate::parameter_store::ParameterRecordConfig {
                offset: 100,
                payload_size: 21,
            },
            offsets: ckps_parameter_offsets(),
            skip_teeth: 12,
            source_policy: CkpsStartupSourcePolicy::FlashReserveOnly,
        };
        let mut eeprom_buffer = [0u8; 23];
        let mut flash_buffer = [0u8; 23];

        let result = engine
            .load_startup_ckps_parameters(
                config,
                &mut eeprom_buffer,
                |_| panic!("EEPROM must not be read in flash-only policy"),
                &mut flash_buffer,
                |address| Ok::<u8, u8>(flash[(address - 100) as usize]),
            )
            .unwrap();

        assert_eq!(
            result.source,
            crate::parameter_store::ParameterRecordSource::FlashReserve
        );
        assert_eq!(engine.ckps.config.wheel_teeth, 60);
    }

    #[test]
    fn engine_rejects_bad_crc_without_replacing_ckps_state() {
        let mut engine = EngineCore::new();
        engine.ckps.synchronized = true;
        engine.ckps.cog = 42;
        let config = CkpsParameterLoadConfig {
            record: crate::parameter_store::ParameterRecordConfig {
                offset: 1,
                payload_size: 9,
            },
            offsets: ckps_parameter_offsets(),
            skip_teeth: 12,
        };
        let mut record = [0u8; 11];

        let result = engine.load_ckps_parameters(config, &mut record, |address| {
            let index = usize::from(address - 1);
            Ok::<u8, u8>(if index < 9 { b'1' } else { 0 })
        });
        assert!(matches!(
            result,
            Err(EngineCkpsLoadError::Load(CkpsParameterLoadError::Record(
                crate::parameter_store::ParameterRecordError::ChecksumMismatch { .. }
            )))
        ));
        assert!(engine.ckps.synchronized);
        assert_eq!(engine.ckps.cog, 42);
        assert_eq!(engine.ckps.config.wheel_teeth, 60);
    }

    #[test]
    fn startup_snapshot_handoff_rejects_policy_mismatch_before_io() {
        let mut engine = EngineCore::new();
        let snapshot = CkpsStartupPolicySnapshot {
            policy: CkpsStartupSourcePolicy::FlashReserveOnly,
        };
        let config = CkpsStartupLoadConfig {
            eeprom_record: crate::parameter_store::ParameterRecordConfig {
                offset: 1,
                payload_size: 21,
            },
            flash_record: crate::parameter_store::ParameterRecordConfig {
                offset: 100,
                payload_size: 21,
            },
            offsets: ckps_parameter_offsets(),
            skip_teeth: 12,
            source_policy: CkpsStartupSourcePolicy::EepromOnly,
        };
        let mut eeprom_buffer = [0u8; 23];
        let mut flash_buffer = [0u8; 23];

        let result: Result<CkpsStartupLoadResult, CkpsStartupPolicyLoadError<()>> = engine.load_startup_ckps_parameters_from_snapshot(
            snapshot,
            config,
            &mut eeprom_buffer,
            |_| panic!("EEPROM callback must not run after policy mismatch"),
            &mut flash_buffer,
            |_| panic!("flash callback must not run after policy mismatch"),
        );

        assert_eq!(
            result,
            Err(CkpsStartupPolicyLoadError::PolicyMismatch {
                snapshot: CkpsStartupSourcePolicy::FlashReserveOnly,
                configured: CkpsStartupSourcePolicy::EepromOnly,
            })
        );
        assert_eq!(engine.ckps_startup_status, CkpsStartupStatus::Failed);
        assert_eq!(engine.ckps_startup_policy, None);
        assert_eq!(engine.ckps.config.wheel_teeth, 60);
    }

    #[test]
    fn startup_snapshot_handoff_accepts_matching_eeprom_policy() {
        let mut engine = EngineCore::new();
        let snapshot = CkpsStartupPolicySnapshot {
            policy: CkpsStartupSourcePolicy::EepromOnly,
        };
        let mut eeprom = [0u8; 23];
        eeprom[3] = 10;
        eeprom[4] = 20;
        eeprom[5] = 4;
        eeprom[6] = 60;
        eeprom[7] = 2;
        eeprom[8..10].copy_from_slice(&640u16.to_le_bytes());
        #[cfg(feature = "fuel_inject")]
        {
            eeprom[10..12].copy_from_slice(&1600i16.to_le_bytes());
            eeprom[12..14].copy_from_slice(&12800i16.to_le_bytes());
            eeprom[14..16].copy_from_slice(&3200i16.to_le_bytes());
            eeprom[16..18].copy_from_slice(&6400i16.to_le_bytes());
            eeprom[18] = 0x21;
            eeprom[19] = 0x12;
            eeprom[20] = 0x12;
        }
        let crc = crate::parameter_store::crc16(&eeprom[..21]);
        eeprom[21..23].copy_from_slice(&crc.to_le_bytes());

        let config = CkpsStartupLoadConfig {
            eeprom_record: crate::parameter_store::ParameterRecordConfig {
                offset: 1,
                payload_size: 21,
            },
            flash_record: crate::parameter_store::ParameterRecordConfig {
                offset: 100,
                payload_size: 21,
            },
            offsets: ckps_parameter_offsets(),
            skip_teeth: 12,
            source_policy: CkpsStartupSourcePolicy::EepromOnly,
        };
        let mut eeprom_buffer = [0u8; 23];
        let mut flash_buffer = [0u8; 23];

        let result = engine
            .load_startup_ckps_parameters_from_snapshot(
                snapshot,
                config,
                &mut eeprom_buffer,
                |address| Ok::<u8, u8>(eeprom[usize::from(address - 1)]),
                &mut flash_buffer,
                |_| panic!("flash callback must not run in EepromOnly policy"),
            )
            .unwrap();

        assert_eq!(
            result.source,
            crate::parameter_store::ParameterRecordSource::Eeprom
        );
        assert_eq!(engine.ckps.config.wheel_teeth, 60);
        assert_eq!(
            engine.ckps_startup_status,
            CkpsStartupStatus::Applied(crate::parameter_store::ParameterRecordSource::Eeprom)
        );
    }

    #[test]
    fn startup_load_prefers_eeprom_then_applies_ckps_parameters() {
        let mut engine = EngineCore::new();
        let mut eeprom = [0u8; 23];
        eeprom[3] = 10;
        eeprom[4] = 20;
        eeprom[5] = 4;
        eeprom[6] = 60;
        eeprom[7] = 2;
        eeprom[8..10].copy_from_slice(&640u16.to_le_bytes());
        #[cfg(feature = "fuel_inject")]
        {
            eeprom[10..12].copy_from_slice(&1600i16.to_le_bytes());
            eeprom[12..14].copy_from_slice(&12800i16.to_le_bytes());
            eeprom[14..16].copy_from_slice(&3200i16.to_le_bytes());
            eeprom[16..18].copy_from_slice(&6400i16.to_le_bytes());
            eeprom[18] = 0x21;
            eeprom[19] = 0x12;
            eeprom[20] = 0x12;
        }
        let crc = crate::parameter_store::crc16(&eeprom[..21]);
        eeprom[21..23].copy_from_slice(&crc.to_le_bytes());

        let config = CkpsStartupLoadConfig {
            eeprom_record: crate::parameter_store::ParameterRecordConfig {
                offset: 1,
                payload_size: 21,
            },
            flash_record: crate::parameter_store::ParameterRecordConfig {
                offset: 100,
                payload_size: 21,
            },
            offsets: ckps_parameter_offsets(),
            skip_teeth: 12,
            source_policy: CkpsStartupSourcePolicy::EepromThenFlashReserve,
        };
        let mut eeprom_buffer = [0u8; 23];
        let mut flash_buffer = [0u8; 23];

        let result = engine
            .load_startup_ckps_parameters(
                config,
                &mut eeprom_buffer,
                |address| Ok::<u8, u8>(eeprom[usize::from(address - 1)]),
                &mut flash_buffer,
                |_| panic!("flash reserve must not be read for valid EEPROM"),
            )
            .unwrap();

        assert_eq!(
            result.source,
            crate::parameter_store::ParameterRecordSource::Eeprom
        );
        assert_eq!(result.settings.wheel_teeth, 60);
        assert_eq!(engine.ckps.config.ignition_cogs, 10);
        assert!(!engine.ckps.synchronized);
        assert_eq!(
            engine.ckps_startup_status,
            CkpsStartupStatus::Applied(crate::parameter_store::ParameterRecordSource::Eeprom)
        );
    }

    #[test]
    fn applying_ckps_parameters_resets_old_sync_and_clears_schedules() {
        let mut ckps = CkpsState::new(CkpsConfig::default_missing_two());
        ckps.synchronized = true;
        ckps.cog = 58;
        ckps.cog360 = 58;
        ckps.period_prev = 500;
        ckps.advance_angle = 480;
        assert!(ckps.configure_ignition_schedule(IgnitionScheduleConfig {
            tdc_cog: 12,
            channel: 0,
            channel_count: 1,
            dwell_ticks: 100,
            dead_time_ticks: 20,
        }));
        #[cfg(feature = "fuel_inject")]
        ckps.configure_injection_schedule(InjectionScheduleConfig {
            phase: 0,
            pulse_width_ticks: 100,
            pulse_reference: InjectionPulseReference::Begin,
            base_tdc_cog: 1,
            channel_count: 1,
        })
        .unwrap();

        let mut settings = ckps_parameter_settings();
        settings.wheel_teeth = 36;
        settings.missing_teeth = 1;
        ckps.apply_parameter_settings(settings).unwrap();

        assert_eq!(ckps.config.wheel_teeth, 36);
        assert_eq!(ckps.config.missing_teeth, 1);
        assert_eq!(ckps.config.skip_teeth, 12);
        assert_eq!(ckps.config.missing_threshold_factor, 640);
        assert_eq!(ckps.config.ignition_cogs, 10);
        assert!(!ckps.synchronized);
        assert_eq!(ckps.cog, 0);
        assert_eq!(ckps.cog360, 0);
        assert_eq!(ckps.period_prev, 0);
        assert_eq!(ckps.advance_angle, 0);
        assert!(ckps.ignition_schedule.is_none());
        #[cfg(feature = "fuel_inject")]
        assert!(ckps.injection_schedule.is_none());
    }

    #[test]
    fn applying_invalid_ckps_parameters_keeps_previous_config_and_state() {
        let mut engine = EngineCore::new();
        engine.ckps.synchronized = true;
        engine.ckps.cog = 42;
        let mut settings = ckps_parameter_settings();
        settings.missing_teeth = settings.wheel_teeth;

        assert_eq!(
            engine.apply_ckps_parameters(settings),
            Err(CkpsParameterError::MissingTeethOutOfRange)
        );
        assert_eq!(engine.ckps.config.wheel_teeth, 60);
        assert_eq!(engine.ckps.config.missing_teeth, 2);
        assert!(engine.ckps.synchronized);
        assert_eq!(engine.ckps.cog, 42);
    }

    #[test]
    fn atomic_schedule_application_configures_geometry_and_ignition() {
        let mut engine = EngineCore::new();
        engine.ckps.synchronized = true;
        let mut request = CkpsScheduleApplication {
            settings: ckps_parameter_settings(),
            dwell_ticks: 500,
            dead_time_ticks: 25,
            period_curr: 1_000,
            ignition_channel: 2,
            #[cfg(feature = "fuel_inject")]
            fuel: InjectionFuel::Petrol,
            #[cfg(feature = "fuel_inject")]
            operation: InjectionOperation::Running,
            #[cfg(feature = "fuel_inject")]
            pulse_width_ticks: 300,
        };
        request.settings.wheel_teeth = 36;
        request.settings.missing_teeth = 1;

        assert!(engine.apply_ckps_schedule(request).is_ok());
        assert_eq!(engine.ckps.config.wheel_teeth, 36);
        assert_eq!(engine.ckps.config.missing_teeth, 1);
        assert_eq!(engine.ckps.period_curr, 1_000);
        assert!(!engine.ckps.synchronized);
        assert_eq!(
            engine.ckps.ignition_schedule,
            Some(IgnitionScheduleConfig {
                tdc_cog: 41,
                channel: 2,
                channel_count: 4,
                dwell_ticks: 500,
                dead_time_ticks: 25,
            })
        );
    }

    #[cfg(feature = "fuel_inject")]
    #[test]
    fn atomic_schedule_application_rejects_invalid_injection_config_without_mutation() {
        let mut engine = EngineCore::new();
        engine.ckps.synchronized = true;
        let mut settings = ckps_parameter_settings();
        settings.injection_config[0] = 0xf2;
        let request = CkpsScheduleApplication {
            settings,
            dwell_ticks: 500,
            dead_time_ticks: 25,
            period_curr: 1_000,
            ignition_channel: 0,
            fuel: InjectionFuel::Petrol,
            operation: InjectionOperation::Running,
            pulse_width_ticks: 300,
        };

        assert_eq!(
            engine.apply_ckps_schedule(request),
            Err(CkpsScheduleApplicationError::Parameter(
                CkpsParameterError::InvalidInjectionConfigMode
            ))
        );
        assert_eq!(engine.ckps.config.wheel_teeth, 60);
        assert!(engine.ckps.synchronized);
    }

    fn engine_at_tooth_seven() -> EngineCore {
        let mut engine = EngineCore::new();
        engine.ckps.config.skip_teeth = 0;
        engine.ckps.icr_prev = 350;
        engine.ckps.period_prev = 1_000;
        engine.ckps.set_advance_angle(480);
        assert!(
            engine
                .ckps
                .configure_ignition_schedule(IgnitionScheduleConfig {
                    tdc_cog: 12,
                    channel: 0,
                    channel_count: 2,
                    dwell_ticks: 100,
                    dead_time_ticks: 20,
                })
        );
        engine.process_ckps_capture(3_350);
        for tooth in 1..=6 {
            engine.process_ckps_capture(3_350 + tooth * 1_000);
        }
        engine
    }

    #[test]
    fn c_parameter_settings_validate_and_map_ckps_geometry() {
        let settings = ckps_parameter_settings();
        assert_eq!(
            settings.ckps_config(),
            Ok(CkpsConfig {
                wheel_teeth: 60,
                missing_teeth: 2,
                skip_teeth: 12,
                missing_threshold_factor: 640,
                ignition_cogs: 10,
            })
        );

        let mut invalid = settings;
        invalid.missing_teeth = 60;
        assert_eq!(
            invalid.ckps_config(),
            Err(CkpsParameterError::MissingTeethOutOfRange)
        );

        invalid = settings;
        invalid.wheel_teeth = 15;
        assert_eq!(
            invalid.ckps_config(),
            Err(CkpsParameterError::UnsupportedWheelGeometry)
        );
    }

    #[test]
    fn c_parameter_settings_distribute_ignition_tdc_by_q8_channel() {
        let settings = ckps_parameter_settings();
        let channel = settings.ignition_schedule_for_channel(2, 500, 25).unwrap();
        assert_eq!(channel.tdc_cog, 65);
        assert_eq!(channel.channel, 2);
        assert_eq!(channel.channel_count, 4);
        assert_eq!(channel.dwell_ticks, 500);
        assert_eq!(channel.dead_time_ticks, 25);

        assert_eq!(
            settings.ignition_schedule_for_channel(4, 500, 25),
            Err(CkpsParameterError::ChannelIndexOutOfRange)
        );

        let mut zero_base = settings;
        zero_base.base_tdc_cog = 0;
        assert_eq!(
            zero_base
                .ignition_schedule_for_channel(0, 500, 25)
                .unwrap()
                .tdc_cog,
            120
        );

        let mut zero_channels = settings;
        zero_channels.channel_count = 0;
        assert_eq!(
            zero_channels.ignition_schedule_for_channel(0, 500, 25),
            Err(CkpsParameterError::ChannelCountOutOfRange)
        );
    }

    #[cfg(feature = "fuel_inject")]
    #[test]
    fn c_parameter_settings_convert_injection_phase_and_reference() {
        let settings = ckps_parameter_settings();
        let petrol = settings
            .injection_schedule(InjectionFuel::Petrol, InjectionOperation::Running, 300)
            .unwrap();
        assert_eq!(petrol.phase, 3_200);
        assert_eq!(petrol.pulse_reference, InjectionPulseReference::Middle);
        assert_eq!(petrol.pulse_width_ticks, 300);
        assert_eq!(petrol.base_tdc_cog, 5);
        assert_eq!(petrol.channel_count, 4);

        let gas = settings
            .injection_schedule(InjectionFuel::Gas, InjectionOperation::Running, 300)
            .unwrap();
        assert_eq!(gas.phase, 2_560);
        assert_eq!(gas.pulse_reference, InjectionPulseReference::End);

        let cranking = settings
            .injection_schedule(InjectionFuel::Gas, InjectionOperation::Cranking, 300)
            .unwrap();
        assert_eq!(cranking.phase, 12_800);
    }

    #[cfg(feature = "fuel_inject")]
    #[test]
    fn c_parameter_settings_decode_injection_config() {
        let settings = ckps_parameter_settings();
        assert_eq!(
            settings.injection_config(InjectionFuel::Petrol).unwrap(),
            InjectionConfigSettings {
                mode: InjectionConfigMode::Simultaneous,
                squirts_per_cycle: 2,
            }
        );

        let mut invalid_mode = settings;
        invalid_mode.injection_config[0] = 0x62;
        assert_eq!(
            invalid_mode.injection_config(InjectionFuel::Petrol),
            Err(CkpsParameterError::InvalidInjectionConfigMode)
        );

        let mut invalid_squirts = settings;
        invalid_squirts.injection_config[0] = 0x15;
        assert_eq!(
            invalid_squirts.injection_config(InjectionFuel::Petrol),
            Err(CkpsParameterError::InvalidSquirtCount)
        );
    }

    #[cfg(feature = "fuel_inject")]
    #[test]
    fn c_parameter_settings_reject_invalid_injection_mode_and_phase() {
        let mut settings = ckps_parameter_settings();
        settings.injection_angle_spec = 0x03;
        assert_eq!(
            settings.injection_schedule(InjectionFuel::Petrol, InjectionOperation::Running, 100),
            Err(CkpsParameterError::InvalidInjectionAngleMode)
        );

        settings.injection_angle_spec = 0;
        settings.injection_timing_running_x16[0] = i16::MAX;
        assert_eq!(
            settings.injection_schedule(InjectionFuel::Petrol, InjectionOperation::Running, 100),
            Err(CkpsParameterError::InjectionPhaseOutOfRange)
        );
    }

    #[test]
    fn capture_queue_preserves_order_and_reports_overflow() {
        let mut captures = CaptureQueue::<2>::new();
        captures.push(100).unwrap();
        captures.push(200).unwrap();
        assert_eq!(captures.push(300), Err(QueueFull));

        assert_eq!(captures.pop(), Some(100));
        assert_eq!(captures.pop(), Some(200));
        assert_eq!(captures.pop(), None);
    }

    #[test]
    fn ckps_missing_tooth_sync_and_reset() {
        let mut ckps = CkpsState::new(CkpsConfig::default_missing_two());
        ckps.config.skip_teeth = 12;
        ckps.cog = 12;
        ckps.period_prev = 50;

        assert!(ckps.on_capture(400));
        assert!(ckps.synchronized);
        assert_eq!(ckps.cog360, 2);
    }

    #[test]
    fn ckps_gap_accounts_for_both_missing_teeth() {
        let mut ckps = CkpsState::new(CkpsConfig::default_missing_two());
        ckps.config.skip_teeth = 0;
        ckps.period_prev = 100;
        assert!(ckps.on_capture(300));
        assert_eq!(ckps.cog, 2);

        let mut capture = 300;
        for _ in 0..57 {
            capture += 100;
            assert!(ckps.on_capture(capture));
        }
        assert_eq!(ckps.cog, 59);
        assert_eq!(ckps.cog360, 59);

        capture += 300;
        assert!(ckps.on_capture(capture));
        assert!(!ckps.error);
        assert_eq!(ckps.cog, 62);
        assert_eq!(ckps.cog360, 2);
    }

    #[test]
    fn missing_tooth_recovery_schedules_against_synthetic_tooth_time() {
        let mut engine = EngineCore::new();
        engine.ckps.config.skip_teeth = 0;
        engine.ckps.period_prev = 100;
        engine.ckps.set_advance_angle(1_920);
        assert!(
            engine
                .ckps
                .configure_ignition_schedule(IgnitionScheduleConfig {
                    tdc_cog: 70,
                    channel: 0,
                    channel_count: 2,
                    dwell_ticks: 100,
                    dead_time_ticks: 20,
                })
        );

        engine.process_ckps_capture(300);
        let mut capture = 300;
        for _ in 0..57 {
            capture += 100;
            engine.process_ckps_capture(capture);
        }
        assert_eq!(engine.ckps.cog, 59);

        capture += 300;
        engine.process_ckps_capture(capture);

        let dwell = engine.ignition_queue.pop().unwrap();
        let spark = engine.ignition_queue.pop().unwrap();
        assert_eq!(dwell.action, IgnitionAction::DwellStart);
        assert_eq!(dwell.deadline, 6_100 + 20);
        assert_eq!(spark.action, IgnitionAction::Spark);
        assert_eq!(spark.deadline, 6_100 + 97);
        assert_eq!(engine.ckps.current_angle, 1_536);
    }

    #[test]
    fn engine_mode_transitions_match_main_loop_rules() {
        let mut engine = EngineCore::new();

        engine.rpm = engine.start_rpm_threshold + 1;
        engine.update_state_machine();
        assert_eq!(engine.mode, EngineMode::Idle);

        engine.throttle_open = true;
        engine.update_state_machine();
        assert_eq!(engine.mode, EngineMode::Work);

        engine.throttle_open = false;
        engine.update_state_machine();
        assert_eq!(engine.mode, EngineMode::Idle);
    }

    #[test]
    fn engine_stop_returns_to_start_and_resets_ckps() {
        let mut engine = EngineCore::new();
        engine.mode = EngineMode::Work;
        engine.ckps.synchronized = true;
        engine
            .ignition_queue
            .push_after(100, 25, 0, IgnitionAction::Spark)
            .unwrap();

        engine.engine_stopped();

        assert_eq!(engine.mode, EngineMode::Start);
        assert_eq!(engine.cog, 0);
        assert!(!engine.ckps.synchronized);
        assert!(engine.ignition_queue.is_empty());
    }

    #[test]
    fn engine_schedules_spark_and_dwell_events() {
        let mut engine = EngineCore::new();
        assert_eq!(
            engine.schedule_dwell(1_000, 192, 1_000, 100, 20, 0),
            Ok(Some(899))
        );
        assert_eq!(engine.schedule_spark(1_000, 192, 1_000, 0), Ok(Some(997)));

        assert_eq!(engine.ignition_queue.len(), 2);
        assert_eq!(
            engine.ignition_queue.pop().unwrap().action,
            IgnitionAction::DwellStart
        );
        assert_eq!(
            engine.ignition_queue.pop().unwrap().action,
            IgnitionAction::Spark
        );
    }

    #[test]
    fn capture_planner_queues_c_derived_dwell_before_spark() {
        let mut engine = engine_at_tooth_seven();
        engine.process_ckps_capture(10_350);

        let timing = WheelTiming::new(60).unwrap();
        let dwell_delay = timing.dwell_delay(288, 1_000, 100, 20).unwrap();
        let spark_delay = timing.spark_delay(288, 1_000).unwrap();
        assert_eq!(engine.ignition_queue.len(), 2);
        let dwell = engine.ignition_queue.pop().unwrap();
        let spark = engine.ignition_queue.pop().unwrap();
        assert_eq!(dwell.action, IgnitionAction::DwellStart);
        assert_eq!(dwell.deadline, 10_350 + dwell_delay);
        assert_eq!(spark.action, IgnitionAction::Spark);
        assert_eq!(spark.deadline, 10_350 + spark_delay);
    }

    #[test]
    fn planner_queue_overflow_latches_schedule_failure() {
        let mut engine = engine_at_tooth_seven();
        engine
            .ignition_queue
            .push_after(10_000, 10, 0, IgnitionAction::Spark)
            .unwrap();
        engine
            .ignition_queue
            .push_after(10_000, 20, 0, IgnitionAction::Spark)
            .unwrap();

        engine.process_ckps_capture(10_350);

        assert!(engine.ckps.schedule_failed());
        assert_eq!(engine.ignition_queue.len(), 3);
    }

    #[cfg(feature = "fuel_inject")]
    #[test]
    fn injection_compare_schedules_a_typed_event() {
        let mut engine = EngineCore::new();
        engine.schedule_injection_compare(1_000, 997, 2).unwrap();
        let event = engine.ignition_queue.pop().unwrap();
        assert_eq!(event.deadline, 1_997);
        assert_eq!(event.channel, 2);
        assert_eq!(event.action, IgnitionAction::InjectionStart);
    }

    #[cfg(feature = "fuel_inject")]
    #[test]
    fn injection_pulse_reference_adjusts_phase_like_c() {
        let mut ckps = CkpsState::new(CkpsConfig::default_missing_two());
        ckps.period_curr = 1_000;

        let mut schedule = InjectionScheduleConfig {
            phase: 3_200,
            pulse_width_ticks: 100,
            pulse_reference: InjectionPulseReference::Begin,
            base_tdc_cog: 1,
            channel_count: 1,
        };
        ckps.configure_injection_schedule(schedule).unwrap();
        let begin_angle = ckps.injection_angles[0];
        ckps.injection_skip_teeth[0] = 3;

        schedule.pulse_reference = InjectionPulseReference::Middle;
        ckps.configure_injection_schedule(schedule).unwrap();
        let middle_angle = ckps.injection_angles[0];
        assert_eq!(ckps.injection_skip_teeth[0], 3);

        schedule.pulse_reference = InjectionPulseReference::End;
        ckps.configure_injection_schedule(schedule).unwrap();
        let end_angle = ckps.injection_angles[0];

        assert_eq!(begin_angle, 20_032);
        assert_eq!(middle_angle, 20_023);
        assert_eq!(end_angle, 20_013);
    }

    #[cfg(feature = "fuel_inject")]
    #[test]
    fn injection_planner_queues_compb_event_in_two_tooth_window() {
        let mut engine = EngineCore::new();
        engine.ckps.config.skip_teeth = 0;
        engine.ckps.period_prev = 1_000;
        assert_eq!(
            engine
                .ckps
                .configure_injection_schedule(InjectionScheduleConfig {
                    phase: (720 * ANGLE_MULTIPLIER - 96) as i16,
                    pulse_width_ticks: 500,
                    pulse_reference: InjectionPulseReference::Begin,
                    base_tdc_cog: 60,
                    channel_count: 1,
                }),
            Ok(())
        );

        engine.process_ckps_capture(3_000);
        let mut capture = 3_000;
        for _ in 0..58 {
            capture += 1_000;
            engine.process_ckps_capture(capture);
        }

        let event = engine.ignition_queue.pop().unwrap();
        let timing = WheelTiming::new(60).unwrap();
        let delay = timing.injection_delay(288, 1_000).unwrap();
        assert_eq!(event.deadline, capture + delay);
        assert_eq!(event.channel, 0);
        assert_eq!(event.action, IgnitionAction::InjectionStart);
        assert!(engine.ignition_queue.is_empty());
    }

    #[cfg(feature = "fuel_inject")]
    #[test]
    fn injection_event_uses_recovered_tooth_timestamp() {
        let mut engine = EngineCore::new();
        engine.ckps.config.skip_teeth = 0;
        engine.ckps.period_prev = 100;
        engine
            .ckps
            .configure_injection_schedule(InjectionScheduleConfig {
                phase: (720 * ANGLE_MULTIPLIER - 96) as i16,
                pulse_width_ticks: 50,
                pulse_reference: InjectionPulseReference::Begin,
                base_tdc_cog: 60,
                channel_count: 1,
            })
            .unwrap();

        engine.process_ckps_capture(300);
        let mut capture = 300;
        for _ in 0..57 {
            capture += 100;
            engine.process_ckps_capture(capture);
        }
        assert_eq!(engine.ckps.cog, 59);

        capture += 300;
        engine.process_ckps_capture(capture);

        let event = engine.ignition_queue.pop().unwrap();
        let delay = WheelTiming::new(60)
            .unwrap()
            .injection_delay(288, 100)
            .unwrap();
        assert_eq!(event.deadline, (capture - 200) + delay);
        assert_eq!(event.action, IgnitionAction::InjectionStart);
    }

    #[cfg(feature = "fuel_inject")]
    #[test]
    fn injection_channels_follow_q8_tooth_spacing() {
        let mut ckps = CkpsState::new(CkpsConfig::default_missing_two());
        ckps.configure_injection_schedule(InjectionScheduleConfig {
            phase: 0,
            pulse_width_ticks: 0,
            pulse_reference: InjectionPulseReference::Begin,
            base_tdc_cog: 1,
            channel_count: 3,
        })
        .unwrap();

        assert_eq!(&ckps.injection_angles[..3], &[192, 7_872, 15_552]);
    }

    #[cfg(feature = "fuel_inject")]
    #[test]
    fn injection_midpoint_requires_a_measured_period() {
        let mut ckps = CkpsState::new(CkpsConfig::default_missing_two());
        assert_eq!(
            ckps.configure_injection_schedule(InjectionScheduleConfig {
                phase: 1_000,
                pulse_width_ticks: 100,
                pulse_reference: InjectionPulseReference::Middle,
                base_tdc_cog: 1,
                channel_count: 1,
            }),
            Err(InjectionScheduleError::PeriodUnavailable)
        );
    }
}
