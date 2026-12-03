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
use crate::timing::IgnitionEvent;
#[cfg(not(target_arch = "avr"))]
use crate::timing::IgnitionQueue;
use crate::timing::{IgnitionAction, QueueFull, WheelTiming};

#[cfg(target_arch = "avr")]
static COG_EVENTS: Mutex<Cell<u16>> = Mutex::new(Cell::new(0));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineMode {
    Start,
    Idle,
    Work,
}

#[derive(Clone, Copy)]
pub struct CkpsConfig {
    pub wheel_teeth: u16,
    pub missing_teeth: u8,
    pub skip_teeth: u16,
    pub missing_threshold_factor: u16,
}

impl CkpsConfig {
    pub const fn default_missing_two() -> Self {
        Self {
            wheel_teeth: 60,
            missing_teeth: 2,
            skip_teeth: 12,
            missing_threshold_factor: 640,
        }
    }
}

pub struct CkpsState {
    pub config: CkpsConfig,
    pub synchronized: bool,
    pub starting_mode: u8,
    pub cog: u16,
    pub cog360: u16,
    pub period_curr: u16,
    pub period_prev: u16,
    pub icr_prev: u16,
    pub stroke_event_pending: bool,
    pub error: bool,
    pub advance_angle: i16,
    pub ignition_enabled: bool,
}

impl CkpsState {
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
            advance_angle: 0,
            ignition_enabled: true,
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
        self.advance_angle = 0;
        self.ignition_enabled = true;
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

    pub fn on_capture(&mut self, capture: u16) -> bool {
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
                    self.period_prev = self.period_curr;
                    return true;
                }
            }
            self.cog = self.cog.wrapping_add(1);
            self.period_prev = self.period_curr;
            return false;
        }

        if self.gap_detected() {
            if self.cog360 != self.config.wheel_teeth.saturating_sub(1) {
                self.error = true;
            }
            self.cog360 = 1;
            self.cog = if self.cog >= self.config.wheel_teeth * 2 {
                1
            } else {
                self.cog.wrapping_add(1)
            };
            self.period_curr = self.period_prev;
            self.stroke_event_pending = true;
        } else {
            self.cog = self.cog.wrapping_add(1);
            self.cog360 = self.cog360.wrapping_add(1);
            if self.cog360 >= self.config.wheel_teeth {
                self.cog360 = 1;
                self.stroke_event_pending = true;
            }
        }

        self.period_prev = self.period_curr;
        true
    }

    pub fn take_stroke_event(&mut self) -> bool {
        core::mem::replace(&mut self.stroke_event_pending, false)
    }

    pub fn set_advance_angle(&mut self, angle: i16) {
        self.advance_angle = angle;
    }

    pub fn enable_ignition(&mut self, enabled: bool) {
        self.ignition_enabled = enabled;
    }
}

pub struct EngineCore {
    pub mode: EngineMode,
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

    #[cfg(feature = "fuel_inject")]
    /// Enqueue an injector delay calculated by the injector timing planner.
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
        crate::timing::overflowed()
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
            let pending = free(|cs| {
                let events = COG_EVENTS.borrow(cs);
                let pending = events.get();
                if pending != 0 {
                    events.set(pending - 1);
                }
                pending != 0
            });
            if pending {
                self.cog_changed();
                unsafe {
                    let low = core::ptr::read_volatile(0x86 as *const u8) as u16;
                    let high = core::ptr::read_volatile(0x87 as *const u8) as u16;
                    let capture = low | (high << 8);
                    let _ = self.ckps.on_capture(capture);
                }
            }
            pending
        }
    }
}

#[cfg(target_arch = "avr")]
pub fn init_ckps_capture() {
    unsafe {
        core::ptr::write_volatile(0x81 as *mut u8, (1 << 6) | 1);
        core::ptr::write_volatile(0x6F as *mut u8, 1 << 5);
    }
}

#[cfg(target_arch = "avr")]
#[avr_device::interrupt(atmega1284p)]
fn TIMER1_CAPT() {
    free(|cs| {
        let events = COG_EVENTS.borrow(cs);
        events.set(events.get().wrapping_add(1));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ckps_missing_tooth_sync_and_reset() {
        let mut ckps = CkpsState::new(CkpsConfig::default_missing_two());
        ckps.config.skip_teeth = 12;
        ckps.cog = 12;
        ckps.period_prev = 50;

        assert!(ckps.on_capture(400));
        assert!(ckps.synchronized);
        assert_eq!(ckps.cog360, 1);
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
}
