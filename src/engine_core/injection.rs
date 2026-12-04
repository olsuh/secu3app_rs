//! Типизированные параметры впрыска и расписания COMPB.

/// Выбор набора топливных углов из C-массивов `inj_timing[2]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InjectionFuel {
    /// Нулевой индекс C-массива — бензин.
    Petrol,
    /// Первый индекс C-массива — газ.
    Gas,
}

impl InjectionFuel {
    pub(crate) const fn index(self) -> usize {
        match self {
            Self::Petrol => 0,
            Self::Gas => 1,
        }
    }
}

/// Выбор набора углов для прокрутки или обычной работы двигателя.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InjectionOperation {
    /// Использовать C-параметр `inj_timing_crk`.
    Cranking,
    /// Использовать C-параметр `inj_timing`.
    Running,
}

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

impl InjectionConfigMode {
    pub(crate) fn from_nibble(value: u8) -> Option<Self> {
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

/// Типизированная конфигурация для одного вида топлива.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InjectionConfigSettings {
    /// Режим: центральный, одновременный, банковый или последовательный.
    pub mode: InjectionConfigMode,
    /// Число впрысков за цикл коленвала.
    pub squirts_per_cycle: u8,
}

/// Привязка заданного угла впрыска к выбранной точке импульса.
///
/// Для середины алгоритм вычитает половину длительности импульса из угла,
/// для конца — полную длительность; это оставляет рассчитанное событие на
/// начале импульса.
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
