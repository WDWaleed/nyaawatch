use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// A retry may start this many seconds before `retry_interval` has passed (D7).
pub const RETRY_TOLERANCE_SECS: i64 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EpState {
    Pending,
    Grabbed,
    HandedOff,
    Completed,
    Missed,
    Skipped,
}

impl EpState {
    pub fn as_str(self) -> &'static str {
        match self {
            EpState::Pending => "Pending",
            EpState::Grabbed => "Grabbed",
            EpState::HandedOff => "HandedOff",
            EpState::Completed => "Completed",
            EpState::Missed => "Missed",
            EpState::Skipped => "Skipped",
        }
    }
}

impl fmt::Display for EpState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for EpState {
    type Err = String;

    fn from_str(s: &str) -> Result<EpState, String> {
        Ok(match s {
            "Pending" => EpState::Pending,
            "Grabbed" => EpState::Grabbed,
            "HandedOff" => EpState::HandedOff,
            "Completed" => EpState::Completed,
            "Missed" => EpState::Missed,
            "Skipped" => EpState::Skipped,
            other => return Err(format!("unknown episode state \"{other}\"")),
        })
    }
}

/// Where tracking starts (D20); resolved once to `Show::first_episode` when the show is added.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackFrom {
    NextAiring,
    AfterWatched,
    Episode(i32),
}

impl fmt::Display for TrackFrom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TrackFrom::NextAiring => f.write_str("next_airing"),
            TrackFrom::AfterWatched => f.write_str("after_watched"),
            TrackFrom::Episode(n) => write!(f, "episode:{n}"),
        }
    }
}

impl FromStr for TrackFrom {
    type Err = String;

    fn from_str(s: &str) -> Result<TrackFrom, String> {
        match s {
            "next_airing" => Ok(TrackFrom::NextAiring),
            "after_watched" => Ok(TrackFrom::AfterWatched),
            other => other
                .strip_prefix("episode:")
                .and_then(|n| n.parse().ok())
                .map(TrackFrom::Episode)
                .ok_or_else(|| format!("unknown track_from \"{other}\"")),
        }
    }
}

/// `weekly <weekday> <HH:MM> <IANA zone>` plus the next episode number (D18).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManualSchedule {
    /// 1 = Monday .. 7 = Sunday
    pub weekday: u8,
    pub time: String,
    pub zone: String,
    pub next_episode: i32,
}

/// One release listed by an `Uncertain` result (D32).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    pub title: String,
    pub info_hash: String,
    pub link: String,
    pub score: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Show {
    /// 0 until the show has been inserted.
    pub id: i64,
    pub mal_id: Option<u32>,
    pub anilist_id: Option<u32>,
    pub title: String,
    pub enabled: bool,
    pub archived: bool,
    pub search_query: Option<String>,
    pub groups: Option<Vec<String>>,
    pub resolution: Option<String>,
    pub delay_minutes: Option<u32>,
    pub episode_offset: i32,
    pub require_dual_audio: Option<bool>,
    pub require_multi_subs: Option<bool>,
    pub aliases: Vec<String>,
    pub schedule_refreshed_at: Option<i64>,
    pub schedule_attempted_at: Option<i64>,
    pub schedule_failures: u32,
    pub save_subdir: String,
    pub manual: Option<ManualSchedule>,
    pub track_from: TrackFrom,
    pub first_episode: i32,
    pub query_title: Option<String>,
}

impl Show {
    pub fn new(title: impl Into<String>) -> Show {
        Show {
            id: 0,
            mal_id: None,
            anilist_id: None,
            title: title.into(),
            enabled: true,
            archived: false,
            search_query: None,
            groups: None,
            resolution: None,
            delay_minutes: None,
            episode_offset: 0,
            require_dual_audio: None,
            require_multi_subs: None,
            aliases: Vec::new(),
            schedule_refreshed_at: None,
            schedule_attempted_at: None,
            schedule_failures: 0,
            save_subdir: String::new(),
            manual: None,
            track_from: TrackFrom::NextAiring,
            first_episode: 1,
            query_title: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Episode {
    pub show_id: i64,
    pub number: i32,
    pub airing_at: i64,
    pub due_at: i64,
    pub window_ends_at: i64,
    pub state: EpState,
    pub searches_completed: u32,
    pub last_attempt_at: Option<i64>,
    pub last_error: Option<String>,
    pub release_title: Option<String>,
    pub info_hash: Option<String>,
    pub grabbed_at: Option<i64>,
    /// With `info_hash` and `release_title` on a `Pending` row: a pick whose hand-off failed (Appendix A 4b, 4c).
    pub pick_url: Option<String>,
    /// Set by `retry`; replaces `window_ends_at` while set (D7).
    pub window_override_until: Option<i64>,
    pub candidates: Vec<Candidate>,
}

impl Episode {
    pub fn pending(
        show_id: i64,
        number: i32,
        airing_at: i64,
        due_at: i64,
        window_ends_at: i64,
    ) -> Episode {
        Episode {
            show_id,
            number,
            airing_at,
            due_at,
            window_ends_at,
            state: EpState::Pending,
            searches_completed: 0,
            last_attempt_at: None,
            last_error: None,
            release_title: None,
            info_hash: None,
            grabbed_at: None,
            pick_url: None,
            window_override_until: None,
            candidates: Vec::new(),
        }
    }

    pub fn has_stored_pick(&self) -> bool {
        self.info_hash.is_some()
    }
}

/// One episode as the schedule provider reports it, with the times already computed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScheduledEpisode {
    pub number: i32,
    pub airing_at: i64,
    pub due_at: i64,
    pub window_ends_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UpsertOptions {
    /// Delete never-attempted `Pending` rows the response no longer contains; only for a complete
    /// provider response, never for a manual schedule.
    pub prune_vanished: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UpsertReport {
    pub inserted: u32,
    pub updated: u32,
    pub revived: u32,
    pub deleted: u32,
}

/// How one schedule refresh of one show ended (D8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshOutcome {
    /// Complete and committed: schedule_refreshed_at is stamped and the failure count resets.
    Success,
    /// An error: only the attempt time changes and the failure count grows.
    Failure,
    /// The deadline ran out: only the attempt time changes.
    Interrupted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removal {
    Deleted,
    Archived,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_round_trip_through_text() {
        for s in [
            EpState::Pending,
            EpState::Grabbed,
            EpState::HandedOff,
            EpState::Completed,
            EpState::Missed,
            EpState::Skipped,
        ] {
            assert_eq!(s.as_str().parse::<EpState>().unwrap(), s);
        }
        assert!("pending".parse::<EpState>().is_err());
    }

    #[test]
    fn track_from_round_trips_through_text() {
        for t in [
            TrackFrom::NextAiring,
            TrackFrom::AfterWatched,
            TrackFrom::Episode(7),
            TrackFrom::Episode(-1),
        ] {
            assert_eq!(t.to_string().parse::<TrackFrom>().unwrap(), t);
        }
        assert!("episode:x".parse::<TrackFrom>().is_err());
        assert!("whenever".parse::<TrackFrom>().is_err());
    }
}
