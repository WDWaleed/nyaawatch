use std::sync::Arc;
use std::time::Duration;

use crate::clock::Clock;

/// One point in time after which work must stop (D31). Every network call and every sleep takes one.
/// Resolution is whole seconds, because the clock counts in seconds.
#[derive(Clone)]
pub struct Deadline {
    clock: Arc<dyn Clock>,
    ends_at: i64,
}

impl Deadline {
    /// A deadline `limit` from now (a fraction of a second counts as a whole one).
    pub fn new(clock: Arc<dyn Clock>, limit: Duration) -> Deadline {
        let secs = limit.as_secs() + u64::from(limit.subsec_nanos() > 0);
        let ends_at = clock.now().saturating_add(secs as i64);
        Deadline { clock, ends_at }
    }

    pub fn ends_at(&self) -> i64 {
        self.ends_at
    }

    pub fn remaining(&self) -> Duration {
        Duration::from_secs((self.ends_at - self.clock.now()).max(0) as u64)
    }

    pub fn expired(&self) -> bool {
        self.remaining().is_zero()
    }

    /// True when at least `min` is left; used to decide whether new work may start.
    pub fn has_at_least(&self, min: Duration) -> bool {
        self.remaining() >= min
    }

    /// The smaller of `timeout` and the time that remains.
    pub fn cap(&self, timeout: Duration) -> Duration {
        timeout.min(self.remaining())
    }

    /// A child deadline that never outlives its parent.
    pub fn sub(&self, limit: Duration) -> Deadline {
        let child = Deadline::new(self.clock.clone(), limit);
        Deadline {
            clock: child.clock,
            ends_at: child.ends_at.min(self.ends_at),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::FakeClock;

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    fn deadline(clock: &Arc<FakeClock>, limit: u64) -> Deadline {
        Deadline::new(clock.clone(), secs(limit))
    }

    #[test]
    fn remaining_shrinks_as_the_clock_advances_and_stops_at_zero() {
        let clock = Arc::new(FakeClock::new(1_000));
        let d = deadline(&clock, 240);
        assert_eq!(d.remaining(), secs(240));
        assert!(!d.expired());
        clock.advance(100);
        assert_eq!(d.remaining(), secs(140));
        clock.advance(140);
        assert_eq!(d.remaining(), secs(0));
        assert!(d.expired());
        clock.advance(1_000);
        assert_eq!(d.remaining(), secs(0), "never negative");
        assert!(d.expired());
    }

    #[test]
    fn a_fraction_of_a_second_rounds_up() {
        let clock = Arc::new(FakeClock::new(0));
        let d = Deadline::new(clock, Duration::from_millis(1_200));
        assert_eq!(d.remaining(), secs(2));
    }

    #[test]
    fn cap_is_the_smaller_of_the_timeout_and_the_time_left() {
        let clock = Arc::new(FakeClock::new(0));
        let d = deadline(&clock, 60);
        assert_eq!(d.cap(secs(20)), secs(20));
        clock.advance(50);
        assert_eq!(d.cap(secs(20)), secs(10));
        clock.advance(10);
        assert_eq!(d.cap(secs(20)), secs(0));
    }

    #[test]
    fn has_at_least_decides_whether_new_work_may_start() {
        let clock = Arc::new(FakeClock::new(0));
        let d = deadline(&clock, 240);
        assert!(d.has_at_least(secs(30)));
        clock.advance(210);
        assert!(d.has_at_least(secs(30)));
        clock.advance(1);
        assert!(!d.has_at_least(secs(30)));
    }

    #[test]
    fn a_child_never_outlives_its_parent() {
        let clock = Arc::new(FakeClock::new(0));
        let parent = deadline(&clock, 240);
        let short = parent.sub(secs(60));
        assert_eq!(short.remaining(), secs(60));
        let long = parent.sub(secs(1_000));
        assert_eq!(long.remaining(), secs(240));
        clock.advance(200);
        assert_eq!(short.remaining(), secs(0));
        assert_eq!(long.remaining(), secs(40));
        let late = parent.sub(secs(60));
        assert_eq!(
            late.remaining(),
            secs(40),
            "capped by what the parent has left"
        );
        assert_eq!(late.ends_at(), parent.ends_at());
    }

    #[test]
    fn a_child_of_an_expired_parent_is_expired() {
        let clock = Arc::new(FakeClock::new(0));
        let parent = deadline(&clock, 10);
        clock.advance(50);
        assert!(parent.sub(secs(60)).expired());
    }
}
