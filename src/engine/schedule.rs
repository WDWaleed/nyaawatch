use std::time::Duration;

use chrono::{Datelike, Days, LocalResult, NaiveDateTime, NaiveTime, TimeDelta, TimeZone, Weekday};
use chrono_tz::Tz;

use crate::clock::Clock;
use crate::config::Config;
use crate::deadline::Deadline;
use crate::error::{Error, Result};
use crate::providers::{MediaStatus, ScheduleProvider, ShowSchedule};
use crate::store::{
    ManualSchedule, RefreshOutcome, ScheduledEpisode, Show, Store, TrackFrom, UpsertOptions,
    UpsertReport,
};

/// `meta` key: no schedule refresh is tried before this time (D8).
pub const REFRESH_BACKOFF_KEY: &str = "refresh_backoff_until";

/// A tick refreshes at most this many shows (D8).
pub const MAX_SHOWS_PER_TICK: u32 = 10;
/// The refresh runs under its own sub-deadline of this length (D8, D31).
pub const REFRESH_BUDGET: Duration = Duration::from_secs(60);
/// No refresh of a show starts when less than this remains of the tick (D31).
pub const MIN_TIME_TO_START: Duration = Duration::from_secs(30);
/// The global backoff after "no network" when no `Retry-After` is known (D8).
pub const UNREACHABLE_BACKOFF: Duration = Duration::from_secs(3600);
/// A manual schedule keeps this many episodes in the future (D18).
pub const MANUAL_FUTURE_EPISODES: usize = 4;
/// A show keeps its primary title plus at most this many aliases (D32).
pub const MAX_ALIASES: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RefreshReport {
    pub upsert: UpsertReport,
    pub aliases_added: usize,
    /// True for a manual schedule, which is refreshed without any request.
    pub manual: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkipReason {
    /// A `429` or a lost connection set a global backoff that has not passed yet.
    Backoff { until: i64 },
    /// Less than 30 s of the tick remain.
    NotEnoughTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StaleReport {
    pub skipped: Option<SkipReason>,
    pub refreshed: Vec<i64>,
    pub failed: Vec<i64>,
    /// The show whose refresh the deadline cut short, if any.
    pub interrupted: Option<i64>,
    /// Set when this call started a global backoff.
    pub backoff_until: Option<i64>,
}

/// Turns provider data into pending episodes, only when needed (D8).
pub struct ScheduleService<'a> {
    pub store: &'a mut Store,
    pub provider: &'a dyn ScheduleProvider,
    pub clock: &'a dyn Clock,
    pub config: &'a Config,
}

impl ScheduleService<'_> {
    fn times(&self, show: &Show, number: i32, airing_at: i64) -> ScheduledEpisode {
        let delay = i64::from(
            show.delay_minutes
                .unwrap_or(self.config.general.delay_minutes),
        ) * 60;
        let due_at = airing_at + delay;
        ScheduledEpisode {
            number,
            airing_at,
            due_at,
            window_ends_at: due_at + i64::from(self.config.general.search_window_hours) * 3600,
        }
    }

    /// Refreshes one show and records how it went (D8). A success is stamped only after the
    /// episodes are committed; an error moves the show to the back of the queue and counts as a
    /// failure; a deadline that ran out only moves it to the back.
    pub fn refresh_show(&mut self, show_id: i64, deadline: &Deadline) -> Result<RefreshReport> {
        let show = self
            .store
            .get_show(show_id)?
            .ok_or_else(|| Error::NotFound(format!("show {show_id}")))?;
        let result = self.refresh_inner(&show, deadline);
        let outcome = match &result {
            Ok(_) => RefreshOutcome::Success,
            Err(Error::Interrupted) => RefreshOutcome::Interrupted,
            Err(e) => {
                tracing::warn!(show = show.id, title = %show.title, error = %e, "schedule refresh failed");
                RefreshOutcome::Failure
            }
        };
        self.store
            .record_refresh_outcome(show.id, self.clock.now(), outcome)?;
        result
    }

    fn refresh_inner(&mut self, show: &Show, deadline: &Deadline) -> Result<RefreshReport> {
        if let Some(manual) = &show.manual {
            return self.refresh_manual(show, manual);
        }
        let min_episode = Some(show.first_episode);
        let schedule = match (show.anilist_id, show.mal_id) {
            (Some(anilist_id), _) => {
                self.provider
                    .find_by_anilist_id(anilist_id, min_episode, deadline)?
            }
            (None, Some(mal_id)) => self
                .provider
                .find_by_mal_id(mal_id, min_episode, deadline)?,
            (None, None) => {
                return Err(Error::Other(format!(
                    "\"{}\" has neither a MyAnimeList nor an AniList id and no manual schedule",
                    show.title
                )));
            }
        }
        .ok_or_else(|| Error::NotFound(format!("AniList has no entry for \"{}\"", show.title)))?;

        let incoming: Vec<ScheduledEpisode> = schedule
            .episodes
            .iter()
            .map(|&(number, airing_at)| self.times(show, number, airing_at))
            .collect();
        // An empty answer is never taken as "every episode was removed".
        let options = UpsertOptions {
            prune_vanished: !incoming.is_empty(),
        };
        let upsert = self.store.upsert_scheduled(show.id, &incoming, options)?;

        let aliases_added = self.merge_provider_data(show.id, &schedule)?;
        Ok(RefreshReport {
            upsert,
            aliases_added,
            manual: false,
        })
    }

    /// Merges the provider's titles and ids into the stored show, re-reading it first so that an
    /// edit made while the network call ran is not overwritten.
    fn merge_provider_data(&mut self, show_id: i64, schedule: &ShowSchedule) -> Result<usize> {
        let Some(mut fresh) = self.store.get_show(show_id)? else {
            return Ok(0);
        };
        let before = fresh.clone();
        let merged = merge_aliases(&fresh.title, &fresh.aliases, &schedule.titles.all());
        let added = merged.len().saturating_sub(fresh.aliases.len());
        fresh.aliases = merged;
        fresh.anilist_id.get_or_insert(schedule.anilist_id);
        if fresh.mal_id.is_none() {
            fresh.mal_id = schedule.mal_id;
        }
        if fresh != before {
            self.store.update_show(&fresh)?;
        }
        Ok(added)
    }

    fn refresh_manual(&mut self, show: &Show, manual: &ManualSchedule) -> Result<RefreshReport> {
        let existing = self.store.episodes_for_show(show.id)?;
        let known: Vec<(i32, i64)> = existing.iter().map(|e| (e.number, e.airing_at)).collect();
        let generated = generate_manual_episodes(manual, &known, self.clock.now())?;
        let incoming: Vec<ScheduledEpisode> = known
            .iter()
            .chain(generated.iter())
            .map(|&(number, airing_at)| self.times(show, number, airing_at))
            .collect();
        let upsert = self.store.upsert_scheduled(
            show.id,
            &incoming,
            UpsertOptions {
                prune_vanished: false,
            },
        )?;
        Ok(RefreshReport {
            upsert,
            aliases_added: 0,
            manual: true,
        })
    }

    /// Appendix A step 2: refreshes up to 10 eligible shows under a 60 s sub-deadline of the tick.
    pub fn refresh_stale_shows(&mut self, tick: &Deadline) -> Result<StaleReport> {
        let mut report = StaleReport::default();
        let now = self.clock.now();
        if let Some(until) = self
            .store
            .meta_get(REFRESH_BACKOFF_KEY)?
            .and_then(|v| v.parse::<i64>().ok())
            .filter(|until| now < *until)
        {
            report.skipped = Some(SkipReason::Backoff { until });
            return Ok(report);
        }
        if !tick.has_at_least(MIN_TIME_TO_START) {
            report.skipped = Some(SkipReason::NotEnoughTime);
            return Ok(report);
        }

        let budget = tick.sub(REFRESH_BUDGET);
        let candidates = self.store.refresh_candidates(
            now,
            MAX_SHOWS_PER_TICK,
            self.config.general.schedule_refresh_hours,
        )?;
        for show in candidates {
            if budget.expired() || !tick.has_at_least(MIN_TIME_TO_START) {
                break;
            }
            match self.refresh_show(show.id, &budget) {
                Ok(_) => report.refreshed.push(show.id),
                Err(Error::Interrupted) => {
                    report.interrupted = Some(show.id);
                    break;
                }
                Err(e) => {
                    report.failed.push(show.id);
                    let wait = e
                        .retry_after()
                        .or_else(|| e.is_unreachable().then_some(UNREACHABLE_BACKOFF));
                    if let Some(wait) = wait {
                        let until = self.clock.now() + wait.as_secs() as i64;
                        self.store
                            .meta_set(REFRESH_BACKOFF_KEY, &until.to_string())?;
                        report.backoff_until = Some(until);
                        break;
                    }
                }
            }
        }
        if !report.refreshed.is_empty() || !report.failed.is_empty() || report.interrupted.is_some()
        {
            tracing::info!(
                refreshed = report.refreshed.len(),
                failed = report.failed.len(),
                interrupted = report.interrupted.is_some(),
                "schedule refresh"
            );
        }
        Ok(report)
    }
}

/// Aliases a show keeps: the ones it already has (user aliases come first and are never dropped to
/// make room), then the provider's titles, without repeats of the primary title or of each other
/// (compared ignoring case and surrounding spaces), up to `MAX_ALIASES`.
pub fn merge_aliases(
    primary: &str,
    existing: &[String],
    provider_titles: &[String],
) -> Vec<String> {
    let key = |s: &str| s.trim().to_lowercase();
    let mut seen = vec![key(primary)];
    let mut out: Vec<String> = Vec::new();
    for title in existing.iter().chain(provider_titles.iter()) {
        let k = key(title);
        if k.is_empty() || seen.contains(&k) {
            continue;
        }
        if out.len() >= MAX_ALIASES {
            // Existing aliases beyond the cap are dropped; provider titles never get in.
            break;
        }
        seen.push(k);
        out.push(title.trim().to_string());
    }
    out
}

/// Resolves `track_from` once, when a show is added (D20), to the first episode that is tracked.
/// `schedule` is a lookup that asked for upcoming episodes only; `watched` is the MAL watched count.
pub fn resolve_first_episode(
    track_from: TrackFrom,
    schedule: &ShowSchedule,
    watched: Option<i32>,
) -> Result<i32> {
    let name = schedule
        .titles
        .romaji
        .as_deref()
        .or(schedule.titles.english.as_deref())
        .unwrap_or("this show");
    match track_from {
        TrackFrom::Episode(n) => Ok(n.max(1)),
        TrackFrom::AfterWatched => Ok(watched.unwrap_or(0).max(0) + 1),
        TrackFrom::NextAiring => {
            if let Some((episode, _)) = schedule.next_airing {
                return Ok(episode);
            }
            match schedule.status {
                MediaStatus::NotYetReleased => Ok(1),
                MediaStatus::Finished | MediaStatus::Cancelled => Err(Error::Api(format!(
                    "{name} has finished airing, so there is no next episode; choose where to start (after the episodes watched, or a given episode)"
                ))),
                _ => Err(Error::Api(format!(
                    "AniList lists no upcoming episode for {name}; choose where to start (after the episodes watched, or a given episode) or try again when a date is announced"
                ))),
            }
        }
    }
}

fn parse_manual(manual: &ManualSchedule) -> Result<(Tz, Weekday, NaiveTime)> {
    let zone: Tz = manual.zone.parse().map_err(|_| {
        Error::Other(format!(
            "unknown time zone \"{}\" in a manual schedule",
            manual.zone
        ))
    })?;
    let weekday = manual
        .weekday
        .checked_sub(1)
        .and_then(|d| Weekday::try_from(d).ok())
        .ok_or_else(|| {
            Error::Other(format!(
                "weekday {} is not 1 (Monday) to 7 (Sunday)",
                manual.weekday
            ))
        })?;
    let time = NaiveTime::parse_from_str(&manual.time, "%H:%M")
        .map_err(|_| Error::Other(format!("\"{}\" is not a time like 23:30", manual.time)))?;
    Ok((zone, weekday, time))
}

/// A local wall-clock time as a unix time. A time that happens twice takes the first; one that does
/// not exist (a clock change skips it) moves forward to the first one that does.
fn resolve_local(zone: &Tz, naive: NaiveDateTime) -> Option<i64> {
    match zone.from_local_datetime(&naive) {
        LocalResult::Single(dt) => Some(dt.timestamp()),
        LocalResult::Ambiguous(first, _) => Some(first.timestamp()),
        LocalResult::None => (1..=3).find_map(|hours| {
            match zone.from_local_datetime(&(naive + TimeDelta::hours(hours))) {
                LocalResult::Single(dt) => Some(dt.timestamp()),
                _ => None,
            }
        }),
    }
}

fn local_date(zone: &Tz, unix: i64) -> Option<chrono::NaiveDate> {
    zone.timestamp_opt(unix, 0)
        .single()
        .map(|dt| dt.date_naive())
}

fn next_occurrence_after(zone: &Tz, weekday: Weekday, time: NaiveTime, now: i64) -> Option<i64> {
    let today = local_date(zone, now)?;
    (0..=14).find_map(|offset| {
        let date = today.checked_add_days(Days::new(offset))?;
        if date.weekday() != weekday {
            return None;
        }
        resolve_local(zone, date.and_time(time)).filter(|ts| *ts > now)
    })
}

/// The same weekday and wall-clock time one week after `unix`, which stays right across a clock change.
fn one_week_later(zone: &Tz, time: NaiveTime, unix: i64) -> Option<i64> {
    let date = local_date(zone, unix)?.checked_add_days(Days::new(7))?;
    resolve_local(zone, date.and_time(time))
}

/// Episodes to add so that four lie in the future (D18). `known` are the stored episodes as
/// `(number, airing_at)`. New episodes continue from the highest known number one week after it;
/// with none known, the first is `next_episode` at the next occurrence of the weekly time.
pub fn generate_manual_episodes(
    manual: &ManualSchedule,
    known: &[(i32, i64)],
    now: i64,
) -> Result<Vec<(i32, i64)>> {
    let (zone, weekday, time) = parse_manual(manual)?;
    let broken =
        || Error::Other("cannot compute the next episode of a manual schedule".to_string());
    let mut future = known.iter().filter(|(_, at)| *at > now).count();
    let (mut number, mut airing_at) = match known.iter().max_by_key(|(n, _)| *n) {
        Some(&(n, at)) => (n + 1, one_week_later(&zone, time, at).ok_or_else(broken)?),
        None => (
            manual.next_episode,
            next_occurrence_after(&zone, weekday, time, now).ok_or_else(broken)?,
        ),
    };
    let mut out = Vec::new();
    // A show that was not refreshed for years would otherwise produce a very long backlog.
    for _ in 0..400 {
        if future >= MANUAL_FUTURE_EPISODES {
            break;
        }
        out.push((number, airing_at));
        if airing_at > now {
            future += 1;
        }
        number += 1;
        airing_at = one_week_later(&zone, time, airing_at).ok_or_else(broken)?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
