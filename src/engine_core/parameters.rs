//! Декодирование и загрузка подмножества параметров C `params_t`.

#[cfg(feature = "fuel_inject")]
use crate::timing::ANGLE_MULTIPLIER;
use crate::timing::WheelTiming;

use super::MAX_CKPS_CHANNELS;
use super::ckps::CkpsConfig;
use super::ignition::IgnitionScheduleConfig;
#[cfg(feature = "fuel_inject")]
use super::injection::{
    InjectionConfigMode, InjectionConfigSettings, InjectionFuel, InjectionOperation,
    InjectionPulseReference, InjectionScheduleConfig,
};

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

/// Смещения CKPS-полей в C `params_t` прошивки SECU-3 v4.9 (2022).
///
/// В этой версии поле `ckps_mttf` ещё отсутствует: порог пропуска задаётся
/// формулой исходного C `miss_num == 3 ? 3.0 * p : (miss_num + 0.5) * p`.
/// Для колеса 60-2 это 2,5 периода, то есть Q8-множитель 640.
///
/// Смещения сняты с `sources/tables.h` коммита `91569f4` (2022-01-03),
/// ближайшего к сборке `SECU-3 firmware v4.9. Build [Jan 17 2022]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CkpsParameterOffsetsV49 {
    /// Смещение `ckps_cogs_btdc`.
    pub cogs_btdc: u16,
    /// Смещение `ckps_engine_cyl`.
    pub engine_cyl: u16,
    /// Смещение `ckps_cogs_num`.
    pub cogs_num: u16,
    /// Смещение `ckps_miss_num`.
    pub miss_num: u16,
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

impl CkpsParameterOffsetsV49 {
    /// Приводит legacy-смещения к общему типу, подставляя неиспользуемый `mttf`.
    ///
    /// `decode_fields` не читает поле `mttf`, а получает порог отдельным
    /// значением, поэтому нулевое смещение здесь никогда не адресуется.
    fn as_offsets_without_mttf(self) -> CkpsParameterOffsets {
        CkpsParameterOffsets {
            cogs_btdc: self.cogs_btdc,
            engine_cyl: self.engine_cyl,
            cogs_num: self.cogs_num,
            miss_num: self.miss_num,
            mttf: 0,
            ignit_cogs: self.ignit_cogs,
            #[cfg(feature = "fuel_inject")]
            inj_timing: self.inj_timing,
            #[cfg(feature = "fuel_inject")]
            inj_timing_crk: self.inj_timing_crk,
            #[cfg(feature = "fuel_inject")]
            inj_anglespec: self.inj_anglespec,
            #[cfg(feature = "fuel_inject")]
            inj_config: self.inj_config,
        }
    }
}

/// Проверенный профиль реальной прошивки SECU-3 v4.9 и её EEPROM-дампа.
///
/// Профиль описывает только layout и значения по умолчанию для полей, которых
/// нет в `params_t`. Он не включает загрузку параметров в штатной прошивке.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CkpsLegacyParameterProfile {
    /// Смещение и размер C `params_t` внутри EEPROM.
    pub record: crate::parameter_store::ParameterRecordConfig,
    /// Смещения CKPS-полей версии v4.9.
    pub offsets: CkpsParameterOffsetsV49,
    /// Q8-множитель порога пропуска, заданный формулой v4.9.
    pub missing_threshold_factor: u16,
    /// Начальное число зубьев до поиска пропуска (`fw_data.exdata.ckps_skip_trig`).
    pub skip_teeth: u16,
}

impl CkpsLegacyParameterProfile {
    /// Профиль дампов `Town_*`: запись с EEPROM offset 1, payload 576 байт.
    ///
    /// `skip_teeth = 5` — значение по умолчанию из `sources/tables.c` v4.9.
    /// Оно не входит в `params_t`, поэтому при необходимости его можно
    /// переопределить, собрав свой `CkpsLegacyParameterProfile`.
    pub const TOWN_V49: Self = Self {
        record: crate::parameter_store::ParameterRecordConfig {
            offset: 1,
            payload_size: 576,
        },
        offsets: CkpsParameterOffsetsV49 {
            cogs_btdc: 108,
            engine_cyl: 110,
            cogs_num: 111,
            miss_num: 112,
            ignit_cogs: 109,
            #[cfg(feature = "fuel_inject")]
            inj_timing: 271,
            #[cfg(feature = "fuel_inject")]
            inj_timing_crk: 281,
            #[cfg(feature = "fuel_inject")]
            inj_anglespec: 321,
            #[cfg(feature = "fuel_inject")]
            inj_config: 231,
        },
        missing_threshold_factor: 640,
        skip_teeth: 5,
    };

    /// Декодирует CKPS-подмножество из уже проверенного payload v4.9.
    pub fn decode(self, payload: &[u8]) -> Result<CkpsParameterSettings, CkpsParameterDecodeError> {
        CkpsParameterSettings::decode_fields(
            payload,
            self.offsets.as_offsets_without_mttf(),
            self.skip_teeth,
            self.missing_threshold_factor,
        )
    }

    /// Загружает запись v4.9 через назначенный reader и проверяет CRC.
    ///
    /// Настройки не применяются к движку: функция только читает и декодирует.
    pub fn load<E, F>(
        self,
        record: &mut [u8],
        read_byte: F,
    ) -> Result<CkpsParameterSettings, CkpsParameterLoadError<E>>
    where
        F: FnMut(u16) -> Result<u8, E>,
    {
        let payload = crate::parameter_store::load_parameter_record(self.record, record, read_byte)
            .map_err(map_parameter_load_error)?;
        self.decode(payload).map_err(CkpsParameterLoadError::Decode)
    }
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
                .map_err(map_parameter_load_error)?;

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
        let missing_threshold_factor = read_u16(payload, offsets.mttf)?;
        Self::decode_fields(payload, offsets, skip_teeth, missing_threshold_factor)
    }

    /// Общая часть декодирования, где порог пропуска уже известен.
    ///
    /// Нужна legacy-профилю v4.9, в котором `ckps_mttf` отсутствует и порог
    /// берётся из формулы исходного C.
    fn decode_fields(
        payload: &[u8],
        offsets: CkpsParameterOffsets,
        skip_teeth: u16,
        missing_threshold_factor: u16,
    ) -> Result<Self, CkpsParameterDecodeError> {
        let wheel_teeth = read_u8(payload, offsets.cogs_num)?;
        let missing_teeth = read_u8(payload, offsets.miss_num)?;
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

fn map_parameter_load_error<E>(
    error: crate::parameter_store::ParameterLoadError<E>,
) -> CkpsParameterLoadError<E> {
    match error {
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
