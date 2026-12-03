const ANGLE_MULTIPLIER: u32 = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WheelTiming {
    wheel_teeth: u16,
    degrees_per_tooth: u16,
    reciprocal: u16,
}

impl WheelTiming {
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

    pub fn spark_delay(&self, angle_to_spark: u16, period_ticks: u16) -> Option<u16> {
        if angle_to_spark > self.degrees_per_tooth.saturating_mul(2) {
            return None;
        }
        self.angle_to_compare_delay(angle_to_spark, period_ticks, 2)
    }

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

    pub fn push_after(
        &mut self,
        timer_now: u16,
        delay_ticks: u16,
        channel: u8,
        action: IgnitionAction,
    ) -> Result<(), QueueFull> {
        if N == 0 || self.len == N {
            return Err(QueueFull);
        }

        self.events[self.head] = Some(IgnitionEvent {
            deadline: timer_now.wrapping_add(delay_ticks),
            channel,
            action,
        });
        self.head = (self.head + 1) % N;
        self.len += 1;
        Ok(())
    }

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
}
