use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::clock::{Clock, FakeClock};
use crate::deadline::Deadline;
use crate::error::{Error, Result};
use crate::http::HttpResponse;

/// Waiting is injected so that tests never really sleep.
pub trait Sleeper: Send + Sync {
    fn sleep(&self, duration: Duration);
}

pub struct ThreadSleeper;

impl Sleeper for ThreadSleeper {
    fn sleep(&self, duration: Duration) {
        std::thread::sleep(duration);
    }
}

/// Advances a `FakeClock` instead of waiting, and remembers every sleep.
pub struct FakeSleeper {
    clock: Arc<FakeClock>,
    slept: Mutex<Vec<Duration>>,
}

impl FakeSleeper {
    pub fn new(clock: Arc<FakeClock>) -> FakeSleeper {
        FakeSleeper {
            clock,
            slept: Mutex::new(Vec::new()),
        }
    }

    pub fn slept(&self) -> Vec<Duration> {
        self.slept.lock().unwrap().clone()
    }

    pub fn total(&self) -> Duration {
        self.slept().iter().sum()
    }
}

impl Sleeper for FakeSleeper {
    fn sleep(&self, duration: Duration) {
        self.slept.lock().unwrap().push(duration);
        self.clock.advance_millis(duration.as_millis() as i64);
    }
}

/// Keeps a minimum spacing between the requests to one service (D6, hard rule 11).
pub struct Pacer {
    clock: Arc<dyn Clock>,
    sleeper: Arc<dyn Sleeper>,
    spacing_ms: AtomicU64,
    last_ms: Mutex<Option<i64>>,
}

impl Pacer {
    pub fn new(clock: Arc<dyn Clock>, sleeper: Arc<dyn Sleeper>, spacing: Duration) -> Pacer {
        Pacer {
            clock,
            sleeper,
            spacing_ms: AtomicU64::new(spacing.as_millis() as u64),
            last_ms: Mutex::new(None),
        }
    }

    /// The spacing that keeps a service at or below `requests` per minute (rounded up).
    pub fn spacing_for(requests_per_minute: u32) -> Duration {
        Duration::from_millis(60_000u64.div_ceil(u64::from(requests_per_minute.max(1))))
    }

    pub fn spacing(&self) -> Duration {
        Duration::from_millis(self.spacing_ms.load(Ordering::SeqCst))
    }

    pub fn set_spacing(&self, spacing: Duration) {
        self.spacing_ms
            .store(spacing.as_millis() as u64, Ordering::SeqCst);
    }

    /// Waits until the spacing since the previous request has passed, then records this request.
    /// A wait that does not fit in what remains of the deadline is not started: the call returns
    /// `Interrupted` and records nothing.
    pub fn acquire(&self, deadline: &Deadline) -> Result<()> {
        if deadline.expired() {
            return Err(Error::Interrupted);
        }
        let mut last = self.last_ms.lock().unwrap();
        let spacing = self.spacing_ms.load(Ordering::SeqCst) as i64;
        let wait = match *last {
            Some(previous) => (previous + spacing - self.clock.now_millis()).max(0),
            None => 0,
        };
        if wait > 0 {
            let wait = Duration::from_millis(wait as u64);
            if wait > deadline.remaining() {
                return Err(Error::Interrupted);
            }
            self.sleeper.sleep(wait);
        }
        *last = Some(self.clock.now_millis());
        Ok(())
    }
}

/// Used when a `429` carries no usable `Retry-After`.
pub const DEFAULT_RETRY_AFTER: Duration = Duration::from_secs(60);

/// The `Retry-After` of a response in seconds, or a minute when it is missing or not a number.
pub fn retry_after(response: &HttpResponse) -> Duration {
    response
        .header("retry-after")
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(Duration::from_secs)
        .unwrap_or(DEFAULT_RETRY_AFTER)
}

/// Sends one request through the pacer and returns the first answer that is not a `429`.
/// A `429` whose `Retry-After` fits in what remains of the deadline is slept and retried once;
/// otherwise (or on a second `429`) it is returned as `RateLimited` without sleeping.
/// `observe` sees every response, including the `429`.
pub fn paced_send(
    pacer: &Pacer,
    sleeper: &dyn Sleeper,
    deadline: &Deadline,
    mut send: impl FnMut() -> Result<HttpResponse>,
    mut observe: impl FnMut(&HttpResponse),
) -> Result<HttpResponse> {
    let mut waited_once = false;
    loop {
        pacer.acquire(deadline)?;
        let response = send()?;
        observe(&response);
        if response.status != 429 {
            return Ok(response);
        }
        let wait = retry_after(&response);
        if waited_once || wait > deadline.remaining() {
            return Err(Error::RateLimited { retry_after: wait });
        }
        sleeper.sleep(wait);
        waited_once = true;
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    struct Rig {
        clock: Arc<FakeClock>,
        sleeper: Arc<FakeSleeper>,
        pacer: Pacer,
    }

    fn rig(spacing_ms: u64) -> Rig {
        let clock = Arc::new(FakeClock::new(1_000));
        let sleeper = Arc::new(FakeSleeper::new(clock.clone()));
        let pacer = Pacer::new(
            clock.clone(),
            sleeper.clone(),
            Duration::from_millis(spacing_ms),
        );
        Rig {
            clock,
            sleeper,
            pacer,
        }
    }

    fn deadline(rig: &Rig, secs: u64) -> Deadline {
        Deadline::new(rig.clock.clone(), Duration::from_secs(secs))
    }

    #[test]
    fn the_first_request_does_not_wait() {
        let rig = rig(2_000);
        rig.pacer.acquire(&deadline(&rig, 60)).unwrap();
        assert!(rig.sleeper.slept().is_empty());
    }

    #[test]
    fn requests_are_never_closer_than_the_spacing() {
        let rig = rig(2_000);
        let d = deadline(&rig, 600);
        let mut starts = Vec::new();
        for _ in 0..6 {
            rig.pacer.acquire(&d).unwrap();
            starts.push(rig.clock.now_millis());
            rig.clock.advance_millis(300);
        }
        for pair in starts.windows(2) {
            assert!(pair[1] - pair[0] >= 2_000, "{starts:?}");
        }
        assert_eq!(rig.sleeper.slept()[0], Duration::from_millis(1_700));
    }

    #[test]
    fn time_that_passed_by_itself_counts_towards_the_spacing() {
        let rig = rig(2_000);
        let d = deadline(&rig, 600);
        rig.pacer.acquire(&d).unwrap();
        rig.clock.advance(5);
        rig.pacer.acquire(&d).unwrap();
        assert!(rig.sleeper.slept().is_empty());
    }

    #[test]
    fn a_wait_that_does_not_fit_in_the_deadline_is_not_started() {
        let rig = rig(5_000);
        let d = deadline(&rig, 3);
        rig.pacer.acquire(&d).unwrap();
        let err = rig.pacer.acquire(&d).unwrap_err();
        assert!(matches!(err, Error::Interrupted), "{err:?}");
        assert!(rig.sleeper.slept().is_empty());
        let before = rig.clock.now_millis();
        let again = rig.pacer.acquire(&d);
        assert!(again.is_err());
        assert_eq!(
            rig.clock.now_millis(),
            before,
            "nothing was recorded or slept"
        );
    }

    #[test]
    fn an_expired_deadline_interrupts_before_anything_else() {
        let rig = rig(2_000);
        let d = deadline(&rig, 1);
        rig.clock.advance(5);
        assert!(matches!(rig.pacer.acquire(&d), Err(Error::Interrupted)));
    }

    #[test]
    fn spacing_follows_the_advertised_limit_and_can_change() {
        assert_eq!(Pacer::spacing_for(30), Duration::from_millis(2_000));
        assert_eq!(Pacer::spacing_for(90), Duration::from_millis(667));
        assert_eq!(Pacer::spacing_for(7), Duration::from_millis(8_572));
        assert_eq!(Pacer::spacing_for(0), Duration::from_millis(60_000));
        let rig = rig(2_000);
        rig.pacer.set_spacing(Duration::from_millis(4_000));
        assert_eq!(rig.pacer.spacing(), Duration::from_millis(4_000));
        let d = deadline(&rig, 600);
        rig.pacer.acquire(&d).unwrap();
        rig.pacer.acquire(&d).unwrap();
        assert_eq!(rig.sleeper.slept(), vec![Duration::from_millis(4_000)]);
    }

    #[test]
    fn the_fake_sleeper_adds_up_its_sleeps() {
        let clock = Arc::new(FakeClock::new(0));
        let sleeper = FakeSleeper::new(clock.clone());
        sleeper.sleep(Duration::from_secs(2));
        sleeper.sleep(Duration::from_millis(500));
        assert_eq!(sleeper.total(), Duration::from_millis(2_500));
        assert_eq!(clock.now_millis(), 2_500);
    }

    fn response(status: u16, headers: &[(&str, &str)]) -> HttpResponse {
        HttpResponse {
            status,
            headers: headers
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            body: String::new(),
        }
    }

    #[test]
    fn retry_after_is_read_as_seconds_with_a_minute_as_the_fallback() {
        assert_eq!(
            retry_after(&response(429, &[("retry-after", "30")])),
            Duration::from_secs(30)
        );
        assert_eq!(
            retry_after(&response(429, &[("retry-after", " 7 ")])),
            Duration::from_secs(7)
        );
        assert_eq!(retry_after(&response(429, &[])), DEFAULT_RETRY_AFTER);
        assert_eq!(
            retry_after(&response(
                429,
                &[("retry-after", "Wed, 21 Oct 2026 07:28:00 GMT")]
            )),
            DEFAULT_RETRY_AFTER
        );
    }

    #[test]
    fn paced_send_retries_a_429_once_after_sleeping_and_sees_every_response() {
        let rig = rig(2_000);
        let d = deadline(&rig, 600);
        let mut answers = vec![response(429, &[("retry-after", "5")]), response(200, &[])];
        let mut seen = Vec::new();
        let sleeper: &dyn Sleeper = rig.sleeper.as_ref();
        let result = paced_send(
            &rig.pacer,
            sleeper,
            &d,
            || Ok(answers.remove(0)),
            |r| seen.push(r.status),
        )
        .unwrap();
        assert_eq!(result.status, 200);
        assert_eq!(seen, vec![429, 200]);
        assert_eq!(rig.sleeper.slept(), vec![Duration::from_secs(5)]);
    }

    #[test]
    fn paced_send_gives_up_on_a_second_429_or_a_wait_that_does_not_fit() {
        let rig = rig(2_000);
        let sleeper: &dyn Sleeper = rig.sleeper.as_ref();
        let err = paced_send(
            &rig.pacer,
            sleeper,
            &deadline(&rig, 600),
            || Ok(response(429, &[("retry-after", "5")])),
            |_| {},
        )
        .unwrap_err();
        assert_eq!(err.retry_after(), Some(Duration::from_secs(5)));
        assert_eq!(rig.sleeper.slept(), vec![Duration::from_secs(5)]);

        let rig2 = self::rig(2_000);
        let sleeper2: &dyn Sleeper = rig2.sleeper.as_ref();
        let err = paced_send(
            &rig2.pacer,
            sleeper2,
            &deadline(&rig2, 10),
            || Ok(response(429, &[("retry-after", "300")])),
            |_| {},
        )
        .unwrap_err();
        assert_eq!(err.retry_after(), Some(Duration::from_secs(300)));
        assert!(rig2.sleeper.slept().is_empty());
    }
}
