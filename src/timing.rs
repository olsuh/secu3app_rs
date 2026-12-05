/// Число целочисленных единиц, используемых для представления одного градуса.
pub const ANGLE_MULTIPLIER: u32 = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WheelTiming {
    wheel_teeth: u16,
    degrees_per_tooth: u16,
    reciprocal: u16,
}

impl WheelTiming {
    /// Создаёт расчётную геометрию колеса.
    ///
    /// `wheel_teeth` — число позиций зубьев на оборот, включая пропуски;
    /// поддерживаются значения от 16 до 200.
    pub fn new(wheel_teeth: u16) -> Option<Self> {
        if !(16..=200).contains(&wheel_teeth) {
            return None;
        }

        let degrees_per_tooth =
            ((((360_u32 << 8) / u32::from(wheel_teeth)) * ANGLE_MULTIPLIER) >> 8) as u16;
        let reciprocal = u16::MAX / degrees_per_tooth;

        Some(Self {
            wheel_teeth,
            degrees_per_tooth,
            reciprocal,
        })
    }

    pub const fn wheel_teeth(&self) -> u16 {
        self.wheel_teeth
    }

    pub const fn degrees_per_tooth(&self) -> u16 {
        self.degrees_per_tooth
    }

    pub const fn reciprocal(&self) -> u16 {
        self.reciprocal
    }

    pub fn normalize_tooth(&self, tooth: i32) -> u16 {
        let revolution = i32::from(self.wheel_teeth) * 2;
        let normalized = tooth.rem_euclid(revolution);
        if normalized == 0 {
            revolution as u16
        } else {
            normalized as u16
        }
    }

    /// Переводит остаток угла до искры в такты Timer1.
    ///
    /// `angle_to_spark` задаётся в единицах `ANGLE_MULTIPLIER`,
    /// `period_ticks` — длительность одного зубового периода. Угол вне окна
    /// двух зубьев отклоняется.
    pub fn spark_delay(&self, angle_to_spark: u16, period_ticks: u16) -> Option<u16> {
        if angle_to_spark > self.degrees_per_tooth.saturating_mul(2) {
            return None;
        }
        self.angle_to_compare_delay(angle_to_spark, period_ticks, 2)
    }

    /// Вычисляет задержку до начала впрыска внутри окна длиной два зуба.
    ///
    /// `angle_to_injection` задаётся в единицах `ANGLE_MULTIPLIER`, а
    /// `period_ticks` — длительность одного зубового периода в тактах Timer1.
    /// Из расчёта вычитаются два такта на задержку COMPB ISR.
    pub fn injection_delay(&self, angle_to_injection: u16, period_ticks: u16) -> Option<u16> {
        if angle_to_injection > self.degrees_per_tooth.saturating_mul(2) {
            return None;
        }
        self.angle_to_compare_delay(angle_to_injection, period_ticks, 2)
    }

    /// Вычисляет момент начала накопления катушки относительно текущего зуба.
    ///
    /// `angle_to_spark` — остаток угла до искры в единицах `ANGLE_MULTIPLIER`;
    /// `period_ticks`, `dwell_ticks` и `dead_time_ticks` измеряются в тактах
    /// Timer1. Возвращает `None`, если до момента начала накопления ещё больше
    /// двух зубовых периодов или промежуточный расчёт переполняется.
    pub fn dwell_delay(
        &self,
        angle_to_spark: i32,
        period_ticks: u16,
        dwell_ticks: u16,
        dead_time_ticks: u16,
    ) -> Option<u16> {
        let period = i32::from(period_ticks);
        let reciprocal_period = period.checked_mul(i32::from(self.reciprocal))? >> 10;
        let time_to_spark = angle_to_spark.checked_mul(reciprocal_period)? >> 6;
        let dwell_start = time_to_spark - i32::from(dwell_ticks);

        if dwell_start >= period * 2 {
            return None;
        }

        Some(dwell_start.max(i32::from(dead_time_ticks)) as u16)
    }

    fn angle_to_compare_delay(
        &self,
        angle: u16,
        period_ticks: u16,
        vector_latency_ticks: u16,
    ) -> Option<u16> {
        let numerator = u32::from(angle)
            .wrapping_mul(u32::from(period_ticks))
            .wrapping_mul(u32::from(self.reciprocal));
        let raw_delay = numerator >> 16;
        let compensated = raw_delay.checked_sub(u32::from(vector_latency_ticks))?;
        u16::try_from(compensated).ok()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IgnitionAction {
    DwellStart,
    Spark,
    InjectionStart,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IgnitionEvent {
    pub deadline: u16,
    pub channel: u8,
    pub action: IgnitionAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueueFull;

pub struct IgnitionQueue<const N: usize> {
    events: [Option<IgnitionEvent>; N],
    head: usize,
    tail: usize,
    len: usize,
}

impl<const N: usize> IgnitionQueue<N> {
    pub const fn new() -> Self {
        Self {
            events: [None; N],
            head: 0,
            tail: 0,
            len: 0,
        }
    }

    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub const fn len(&self) -> usize {
        self.len
    }

    pub const fn is_full(&self) -> bool {
        self.len == N
    }

    pub fn push(&mut self, event: IgnitionEvent) -> Result<(), QueueFull> {
        if N == 0 || self.len == N {
            return Err(QueueFull);
        }

        self.events[self.head] = Some(event);
        self.head = (self.head + 1) % N;
        self.len += 1;
        Ok(())
    }

    pub fn push_after(
        &mut self,
        timer_now: u16,
        delay_ticks: u16,
        channel: u8,
        action: IgnitionAction,
    ) -> Result<(), QueueFull> {
        self.push(IgnitionEvent {
            deadline: timer_now.wrapping_add(delay_ticks),
            channel,
            action,
        })
    }
}

#[cfg(target_arch = "avr")]
mod timer1_compare {
    use super::{
        IgnitionAction, IgnitionEvent, IgnitionQueue, QueueFull, compare_register_value,
        first_compare_value,
    };
    use avr_device::interrupt::{Mutex, free};
    use core::cell::{Cell, RefCell};

    const OCIE1A: u8 = 1 << 1;
    const OCF1A: u8 = 1 << 1;
    #[cfg(feature = "fuel_inject")]
    const OCIE1B: u8 = 1 << 2;
    #[cfg(feature = "fuel_inject")]
    const OCF1B: u8 = 1 << 2;
    static SCHEDULED: Mutex<RefCell<IgnitionQueue<3>>> =
        Mutex::new(RefCell::new(IgnitionQueue::new()));
    static DISPATCHED: Mutex<RefCell<IgnitionQueue<4>>> =
        Mutex::new(RefCell::new(IgnitionQueue::new()));
    #[cfg(feature = "fuel_inject")]
    static INJECTION_PENDING: Mutex<Cell<Option<IgnitionEvent>>> = Mutex::new(Cell::new(None));
    static DISPATCH_OVERFLOW: Mutex<Cell<bool>> = Mutex::new(Cell::new(false));

    fn timer1() -> &'static avr_device::atmega1284p::tc1::RegisterBlock {
        unsafe { &*avr_device::atmega1284p::TC1::ptr() }
    }

    fn write_ocr1a(value: u16) {
        timer1()
            .ocr1a()
            .write(|writer| unsafe { writer.bits(value) });
    }

    #[cfg(feature = "fuel_inject")]
    fn write_ocr1b(value: u16) {
        timer1()
            .ocr1b()
            .write(|writer| unsafe { writer.bits(value) });
    }

    fn set_compare_a_enabled(enabled: bool) {
        timer1().timsk1().modify(|reader, writer| unsafe {
            writer.bits(if enabled {
                reader.bits() | OCIE1A
            } else {
                reader.bits() & !OCIE1A
            })
        });
    }

    #[cfg(feature = "fuel_inject")]
    fn set_compare_b_enabled(enabled: bool) {
        timer1().timsk1().modify(|reader, writer| unsafe {
            writer.bits(if enabled {
                reader.bits() | OCIE1B
            } else {
                reader.bits() & !OCIE1B
            })
        });
    }

    fn arm_compare_a(deadline: u16) {
        timer1()
            .tifr1()
            .write(|writer| unsafe { writer.bits(OCF1A) });
        write_ocr1a(deadline);
        set_compare_a_enabled(true);
    }

    #[cfg(feature = "fuel_inject")]
    fn arm_compare_b(deadline: u16) {
        timer1()
            .tifr1()
            .write(|writer| unsafe { writer.bits(OCF1B) });
        write_ocr1b(deadline);
        set_compare_b_enabled(true);
    }

    pub fn enqueue_ignition(
        timer_now: u16,
        delay_ticks: u16,
        channel: u8,
        action: IgnitionAction,
    ) -> Result<(), QueueFull> {
        free(|cs| {
            let scheduled = SCHEDULED.borrow(cs);
            let mut queue = scheduled.borrow_mut();
            let was_empty = queue.is_empty();
            queue.push_after(timer_now, delay_ticks, channel, action)?;
            if was_empty {
                let deadline = timer_now.wrapping_add(delay_ticks);
                let now = timer1().tcnt1().read().bits();
                arm_compare_a(first_compare_value(now, deadline));
            }
            Ok(())
        })
    }

    #[cfg(feature = "fuel_inject")]
    pub fn enqueue_injection(
        timer_now: u16,
        delay_ticks: u16,
        channel: u8,
    ) -> Result<(), QueueFull> {
        free(|cs| {
            let pending = INJECTION_PENDING.borrow(cs);
            if pending.get().is_some() {
                return Err(QueueFull);
            }

            pending.set(Some(IgnitionEvent {
                deadline: timer_now.wrapping_add(delay_ticks),
                channel,
                action: IgnitionAction::InjectionStart,
            }));
            let now = timer1().tcnt1().read().bits();
            arm_compare_b(first_compare_value(
                now,
                timer_now.wrapping_add(delay_ticks),
            ));
            Ok(())
        })
    }

    pub fn clear_scheduled() {
        free(|cs| {
            SCHEDULED.borrow(cs).borrow_mut().clear();
            DISPATCHED.borrow(cs).borrow_mut().clear();
            set_compare_a_enabled(false);
            #[cfg(feature = "fuel_inject")]
            set_compare_b_enabled(false);
            #[cfg(feature = "fuel_inject")]
            INJECTION_PENDING.borrow(cs).set(None);
            DISPATCH_OVERFLOW.borrow(cs).set(false);
        });
    }

    pub fn pop_dispatched() -> Option<IgnitionEvent> {
        free(|cs| DISPATCHED.borrow(cs).borrow_mut().pop())
    }

    pub fn overflowed() -> bool {
        free(|cs| DISPATCH_OVERFLOW.borrow(cs).get())
    }

    #[avr_device::interrupt(atmega1284p)]
    fn TIMER1_COMPA() {
        #[cfg(any(feature = "bench_hall", feature = "bench_ckps"))]
        {
            // Стендовый выход: событие применяется к PD4 прямо в ISR,
            // поэтому очередь DISPATCHED и главный цикл не участвуют.
            let event = free(|cs| {
                let scheduled = SCHEDULED.borrow(cs);
                let mut queue = scheduled.borrow_mut();
                let Some(event) = queue.pop() else {
                    set_compare_a_enabled(false);
                    return None;
                };

                if let Some(next) = queue.peek() {
                    let now = timer1().tcnt1().read().bits();
                    arm_compare_a(compare_register_value(now, next.deadline));
                } else {
                    set_compare_a_enabled(false);
                }
                Some(event)
            });
            if let Some(event) = event {
                crate::engine_core::bench_output::apply(event.action);
            }
        }

        #[cfg(not(any(feature = "bench_hall", feature = "bench_ckps")))]
        {
            free(|cs| {
                let dispatched = DISPATCHED.borrow(cs);
                let mut completed = dispatched.borrow_mut();
                if completed.is_full() {
                    DISPATCH_OVERFLOW.borrow(cs).set(true);
                    set_compare_a_enabled(false);
                    return;
                }

                let scheduled = SCHEDULED.borrow(cs);
                let mut queue = scheduled.borrow_mut();
                let Some(event) = queue.pop() else {
                    set_compare_a_enabled(false);
                    return;
                };
                let _ = completed.push(event);

                if let Some(next) = queue.peek() {
                    let now = timer1().tcnt1().read().bits();
                    arm_compare_a(compare_register_value(now, next.deadline));
                } else {
                    set_compare_a_enabled(false);
                }
            });
        }
    }

    #[cfg(feature = "fuel_inject")]
    #[avr_device::interrupt(atmega1284p)]
    fn TIMER1_COMPB() {
        free(|cs| {
            set_compare_b_enabled(false);
            let pending = INJECTION_PENDING.borrow(cs);
            let Some(event) = pending.get() else {
                return;
            };

            let dispatched = DISPATCHED.borrow(cs);
            let mut completed = dispatched.borrow_mut();
            if completed.is_full() {
                DISPATCH_OVERFLOW.borrow(cs).set(true);
                return;
            }

            let _ = completed.push(event);
            pending.set(None);
        });
    }
}

#[cfg(all(target_arch = "avr", feature = "fuel_inject"))]
pub use timer1_compare::enqueue_injection;
#[cfg(target_arch = "avr")]
pub use timer1_compare::{clear_scheduled, enqueue_ignition, overflowed, pop_dispatched};

const COMPARE_LATE_GUARD: u16 = 65_520;
const COMPARE_MIN_LEAD: u16 = 2;

fn compare_register_value(now: u16, deadline: u16) -> u16 {
    let remaining = deadline.wrapping_sub(now);
    if remaining <= COMPARE_MIN_LEAD || remaining > COMPARE_LATE_GUARD {
        now.wrapping_add(COMPARE_MIN_LEAD)
    } else {
        deadline.wrapping_sub(COMPARE_MIN_LEAD)
    }
}

fn first_compare_value(now: u16, deadline: u16) -> u16 {
    let remaining = deadline.wrapping_sub(now);
    if remaining <= COMPARE_MIN_LEAD || remaining > COMPARE_LATE_GUARD {
        now.wrapping_add(COMPARE_MIN_LEAD)
    } else {
        deadline
    }
}

impl<const N: usize> IgnitionQueue<N> {
    pub fn peek(&self) -> Option<IgnitionEvent> {
        if self.len == 0 {
            return None;
        }
        self.events[self.tail]
    }

    pub fn pop(&mut self) -> Option<IgnitionEvent> {
        if self.len == 0 {
            return None;
        }

        let event = self.events[self.tail].take();
        self.tail = (self.tail + 1) % N;
        self.len -= 1;
        event
    }

    pub fn clear(&mut self) {
        self.events = [None; N];
        self.head = 0;
        self.tail = 0;
        self.len = 0;
    }
}

impl<const N: usize> Default for IgnitionQueue<N> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_geometry_matches_c_fixed_point_calculation() {
        let timing = WheelTiming::new(60).unwrap();
        assert_eq!(timing.degrees_per_tooth(), 192);
        assert_eq!(timing.reciprocal(), 341);
        assert_eq!(timing.normalize_tooth(0), 120);
        assert_eq!(timing.normalize_tooth(-1), 119);
    }

    #[test]
    fn spark_delay_matches_c_timer_compensation() {
        let timing = WheelTiming::new(60).unwrap();
        assert_eq!(timing.spark_delay(192, 1000), Some(997));
        assert_eq!(timing.spark_delay(385, 1000), None);
        assert_eq!(timing.spark_delay(1, 1), None);
    }

    #[test]
    fn injection_delay_matches_compb_timer_compensation() {
        let timing = WheelTiming::new(60).unwrap();
        assert_eq!(timing.injection_delay(192, 1000), Some(997));
        assert_eq!(timing.injection_delay(385, 1000), None);
    }

    #[test]
    fn dwell_is_only_queued_inside_two_tooth_window() {
        let timing = WheelTiming::new(60).unwrap();
        assert_eq!(timing.dwell_delay(192, 1000, 100, 20), Some(899));
        assert_eq!(timing.dwell_delay(20_000, 1000, 10, 20), None);
        assert_eq!(timing.dwell_delay(-100, 1000, 100, 20), Some(20));
    }

    #[test]
    fn ignition_queue_preserves_fifo_and_timer_wrap() {
        let mut queue = IgnitionQueue::<2>::new();
        queue
            .push_after(65_530, 10, 1, IgnitionAction::DwellStart)
            .unwrap();
        queue
            .push_after(65_530, 25, 1, IgnitionAction::Spark)
            .unwrap();

        assert_eq!(queue.peek().unwrap().deadline, 4);
        assert_eq!(queue.len(), 2);
        assert_eq!(queue.pop().unwrap().action, IgnitionAction::DwellStart);
        assert_eq!(queue.pop().unwrap().action, IgnitionAction::Spark);
        assert!(queue.is_empty());
    }

    #[test]
    fn ignition_queue_reports_overflow() {
        let mut queue = IgnitionQueue::<1>::new();
        queue.push_after(0, 10, 0, IgnitionAction::Spark).unwrap();
        assert_eq!(
            queue.push_after(0, 20, 1, IgnitionAction::Spark),
            Err(QueueFull)
        );
    }

    #[test]
    fn compare_dispatch_compensates_late_events_and_wraparound() {
        assert_eq!(compare_register_value(100, 200), 198);
        assert_eq!(compare_register_value(200, 201), 202);
        assert_eq!(compare_register_value(200, 200), 202);
        assert_eq!(compare_register_value(200, 202), 202);
        assert_eq!(compare_register_value(65_530, 5), 3);
    }

    #[test]
    fn first_compare_handles_main_loop_lateness_and_wraparound() {
        assert_eq!(first_compare_value(100, 200), 200);
        assert_eq!(first_compare_value(200, 201), 202);
        assert_eq!(first_compare_value(210, 200), 212);
        assert_eq!(first_compare_value(65_530, 5), 5);
    }

    #[test]
    fn dispatch_queue_capacity_is_bounded_and_reports_overflow() {
        let mut queue = IgnitionQueue::<4>::new();
        for channel in 0..4 {
            queue
                .push_after(100, u16::from(channel), channel, IgnitionAction::Spark)
                .unwrap();
        }

        assert!(queue.is_full());
        assert_eq!(
            queue.push_after(100, 10, 4, IgnitionAction::Spark),
            Err(QueueFull)
        );
    }
}
