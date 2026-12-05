//! Ядро двигателя: режимы, состояние CKPS и связка с Timer1.
//!
//! Модуль оставлен фасадом: типы разложены по подмодулям, а публичные имена
//! повторно экспортируются здесь, чтобы путь `engine_core::*` не менялся.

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
use core::cell::{Cell, RefCell};

#[cfg(target_arch = "avr")]
use crate::timing::IgnitionEvent;
#[cfg(not(target_arch = "avr"))]
use crate::timing::IgnitionQueue;
use crate::timing::{IgnitionAction, QueueFull, WheelTiming};

#[cfg(all(target_arch = "avr", feature = "bench_hall"))]
pub mod bench;
#[cfg(all(target_arch = "avr", feature = "bench_ckps"))]
pub mod bench_ckps;
#[cfg(all(
    target_arch = "avr",
    any(feature = "bench_hall", feature = "bench_ckps")
))]
pub(crate) mod bench_output;
#[cfg(all(target_arch = "avr", feature = "bench_debug_uart"))]
pub mod bench_uart;
mod ckps;
pub mod debug_frame;
#[cfg(any(not(target_arch = "avr"), feature = "bench_debug_uart"))]
mod debug_transport;
/// Декодер трамблера (`HALL_SYNC`) и управление накоплением (`DWELL_CONTROL`).
///
/// На хосте модуль компилируется всегда, чтобы поведение было покрыто
/// тестами. Для AVR код включается только фичей `hall_sync`, как и
/// соответствующий `#if defined(HALL_SYNC)` в исходном C.
#[cfg(any(not(target_arch = "avr"), feature = "hall_sync"))]
mod hall;
#[cfg(any(not(target_arch = "avr"), feature = "hall_sync"))]
mod hall_ignition;
mod ignition;
#[cfg(feature = "fuel_inject")]
mod injection;
#[cfg(any(
    not(target_arch = "avr"),
    feature = "hall_sync",
    feature = "bench_ckps"
))]
mod output;
mod parameters;
pub mod snapshot;
mod startup;
#[cfg(test)]
mod tests;

pub use ckps::{
    CkpsConfig, CkpsScheduleApplication, CkpsScheduleApplicationError, CkpsState, PlannedTimerEvent,
};
pub use debug_frame::{
    DEBUG_FRAME_LEN, DEBUG_FRAME_MAGIC, DEBUG_FRAME_VERSION, DebugFrame, DebugFrameError,
};
#[cfg(any(not(target_arch = "avr"), feature = "hall_sync"))]
pub use hall::{HallConfig, HallEdge, HallError, HallEvent, HallOutput, HallState};
#[cfg(any(not(target_arch = "avr"), feature = "hall_sync"))]
pub use hall_ignition::HallIgnition;
pub use ignition::IgnitionScheduleConfig;
#[cfg(feature = "fuel_inject")]
pub use injection::{
    InjectionConfigMode, InjectionConfigSettings, InjectionFuel, InjectionOperation,
    InjectionPulseReference, InjectionScheduleConfig, InjectionScheduleError,
};
#[cfg(all(
    target_arch = "avr",
    any(feature = "hall_sync", feature = "bench_ckps")
))]
pub use output::PortD4IgnitionPin;
#[cfg(any(
    not(target_arch = "avr"),
    feature = "hall_sync",
    feature = "bench_ckps"
))]
pub use output::{IgnitionEnableConditions, IgnitionOutput, IgnitionPin};
pub use parameters::{
    CkpsLegacyParameterProfile, CkpsParameterDecodeError, CkpsParameterError,
    CkpsParameterLoadConfig, CkpsParameterLoadError, CkpsParameterOffsets, CkpsParameterOffsetsV49,
    CkpsParameterSettings, EngineCkpsLoadError,
};
pub use snapshot::{EngineFaults, EngineStateSnapshot};
pub use startup::{
    CkpsStartupLoadConfig, CkpsStartupLoadError, CkpsStartupLoadResult, CkpsStartupPolicyLoadError,
    CkpsStartupPolicySnapshot, CkpsStartupSourcePolicy, CkpsStartupStatus,
};

/// Максимум логических каналов совпадает с `IGN_CHANNELS_MAX` в исходном CKPS.
pub(crate) const MAX_CKPS_CHANNELS: u8 = 8;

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

    #[cfg(any(not(target_arch = "avr"), not(feature = "bench_hall")))]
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

    /// Условия разрешения стендового выхода зажигания по состоянию CKPS.
    ///
    /// Метод ничего не переключает: он только собирает признаки
    /// синхронизации, ошибки декодера, отказа планировщика, переполнения
    /// захватов и остановки. `capture_overflow` передаётся явно, потому что на
    /// хосте очереди захватов нет.
    #[cfg(any(
        not(target_arch = "avr"),
        feature = "hall_sync",
        feature = "bench_ckps"
    ))]
    pub fn ignition_enable_conditions(
        &self,
        capture_overflow: bool,
        stopped: bool,
    ) -> output::IgnitionEnableConditions {
        output::IgnitionEnableConditions {
            synchronized: self.ckps.synchronized,
            decoder_error: self.ckps.error,
            schedule_failed: self.ckps.schedule_failed(),
            capture_overflow,
            stopped,
        }
    }

    /// Собирает переносимый снимок состояния двигателя.
    ///
    /// Метод ничего не переключает и не читает EEPROM. Флаги переполнений и
    /// остановки передаются явно через [`EngineFaults`], потому что на AVR они
    /// живут в статике прерываний, а на хосте очередей нет.
    pub fn snapshot(&self, faults: EngineFaults) -> EngineStateSnapshot {
        EngineStateSnapshot {
            mode: self.mode,
            cog: self.cog,
            cog360: u16::from(self.cog360),
            rpm: self.rpm,
            synchronized: self.ckps.synchronized,
            advance_angle: self.ckps.advance_angle,
            ignition_enabled: self.ckps.ignition_enabled,
            decoder_error: self.ckps.error,
            schedule_failed: self.ckps.schedule_failed(),
            capture_overflow: faults.capture_overflow,
            timed_event_overflow: faults.timed_event_overflow,
            stopped: faults.stopped,
        }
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

#[cfg(all(target_arch = "avr", not(feature = "bench_hall")))]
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

#[cfg(all(target_arch = "avr", not(feature = "bench_hall")))]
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

#[cfg(all(target_arch = "avr", not(feature = "bench_hall")))]
#[avr_device::interrupt(atmega1284p)]
fn TIMER1_CAPT() {
    let capture = timer1_registers().icr1().read().bits();
    free(|cs| {
        if CKPS_CAPTURES.borrow(cs).borrow_mut().push(capture).is_err() {
            CKPS_CAPTURE_OVERFLOW.borrow(cs).set(true);
        }
    });
}
