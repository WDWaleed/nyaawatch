use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// The only source of "now" (D5): UTC unix seconds. `now_millis` exists for pacing, where whole
/// seconds are too coarse to keep a 2 s spacing honest.
pub trait Clock: Send + Sync {
    fn now(&self) -> i64;

    fn now_millis(&self) -> i64 {
        self.now().saturating_mul(1000)
    }
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> i64 {
        self.now_millis().div_euclid(1000)
    }

    fn now_millis(&self) -> i64 {
        match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(after) => after.as_millis() as i64,
            Err(before) => -(before.duration().as_millis() as i64),
        }
    }
}

/// A clock that only moves when told to, for tests.
pub struct FakeClock(AtomicI64);

impl FakeClock {
    pub fn new(start: i64) -> FakeClock {
        FakeClock(AtomicI64::new(start.saturating_mul(1000)))
    }

    pub fn set(&self, now: i64) {
        self.0.store(now.saturating_mul(1000), Ordering::SeqCst);
    }

    pub fn advance(&self, seconds: i64) {
        self.advance_millis(seconds.saturating_mul(1000));
    }

    pub fn advance_millis(&self, millis: i64) {
        self.0.fetch_add(millis, Ordering::SeqCst);
    }
}

impl Clock for FakeClock {
    fn now(&self) -> i64 {
        self.now_millis().div_euclid(1000)
    }

    fn now_millis(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fake_clock_moves_only_when_told_to() {
        let clock = FakeClock::new(1_000);
        assert_eq!(clock.now(), 1_000);
        assert_eq!(clock.now(), 1_000);
        clock.advance(90);
        assert_eq!(clock.now(), 1_090);
        clock.set(5);
        assert_eq!(clock.now(), 5);
        clock.advance(-10);
        assert_eq!(clock.now(), -5);
    }

    #[test]
    fn milliseconds_accumulate_into_whole_seconds() {
        let clock = FakeClock::new(10);
        assert_eq!(clock.now_millis(), 10_000);
        clock.advance_millis(999);
        assert_eq!((clock.now(), clock.now_millis()), (10, 10_999));
        clock.advance_millis(1);
        assert_eq!((clock.now(), clock.now_millis()), (11, 11_000));
    }

    #[test]
    fn the_system_clock_reads_a_plausible_unix_time() {
        let now = SystemClock.now();
        assert!(now > 1_700_000_000, "{now}");
        assert!(SystemClock.now() >= now);
        let millis = SystemClock.now_millis();
        assert!(millis / 1000 >= now);
    }
}
