pub mod anilist;
pub mod mal_api;
pub mod ratelimit;

use crate::deadline::Deadline;
use crate::error::Result;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaStatus {
    Releasing,
    Finished,
    NotYetReleased,
    Cancelled,
    Hiatus,
    Other(String),
}

impl MediaStatus {
    pub fn from_anilist(value: &str) -> MediaStatus {
        match value {
            "RELEASING" => MediaStatus::Releasing,
            "FINISHED" => MediaStatus::Finished,
            "NOT_YET_RELEASED" => MediaStatus::NotYetReleased,
            "CANCELLED" => MediaStatus::Cancelled,
            "HIATUS" => MediaStatus::Hiatus,
            other => MediaStatus::Other(other.to_string()),
        }
    }

    pub fn from_mal(value: &str) -> MediaStatus {
        match value {
            "currently_airing" => MediaStatus::Releasing,
            "finished_airing" => MediaStatus::Finished,
            "not_yet_aired" => MediaStatus::NotYetReleased,
            other => MediaStatus::Other(other.to_string()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShowTitles {
    pub romaji: Option<String>,
    pub english: Option<String>,
    pub native: Option<String>,
    pub synonyms: Vec<String>,
}

impl ShowTitles {
    /// Romaji, English, synonyms, then the native title; trimmed, empty ones dropped, repeats removed.
    pub fn all(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let candidates = self
            .romaji
            .iter()
            .chain(self.english.iter())
            .chain(self.synonyms.iter())
            .chain(self.native.iter());
        for title in candidates {
            let title = title.trim();
            if !title.is_empty() && !out.iter().any(|t| t == title) {
                out.push(title.to_string());
            }
        }
        out
    }
}

/// A show and the episodes whose air times are known (the ones from `min_episode` on).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShowSchedule {
    pub anilist_id: u32,
    pub mal_id: Option<u32>,
    pub titles: ShowTitles,
    pub status: MediaStatus,
    pub format: Option<String>,
    pub total_episodes: Option<i32>,
    /// `(episode, airing_at)` of the next episode to air, if AniList knows one.
    pub next_airing: Option<(i32, i64)>,
    /// `(episode, airing_at)` in ascending order of episode.
    pub episodes: Vec<(i32, i64)>,
}

/// The status of an entry on a MyAnimeList list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListStatus {
    Watching,
    Completed,
    OnHold,
    Dropped,
    PlanToWatch,
    Other(String),
}

impl ListStatus {
    pub fn from_mal(value: &str) -> ListStatus {
        match value {
            "watching" => ListStatus::Watching,
            "completed" => ListStatus::Completed,
            "on_hold" => ListStatus::OnHold,
            "dropped" => ListStatus::Dropped,
            "plan_to_watch" => ListStatus::PlanToWatch,
            other => ListStatus::Other(other.to_string()),
        }
    }
}

/// One anime on the user's list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListEntry {
    pub mal_id: u32,
    pub title: String,
    pub title_english: Option<String>,
    pub synonyms: Vec<String>,
    pub list_status: ListStatus,
    /// Episodes the user has watched.
    pub watched: i32,
    /// `None` when MAL does not know the count (it reports 0).
    pub total: Option<i32>,
    pub airing_status: MediaStatus,
}

/// The weekly broadcast MAL lists for a show, in Japanese time (D18).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Broadcast {
    /// 1 = Monday .. 7 = Sunday
    pub weekday: u8,
    /// `HH:MM` in JST
    pub time: String,
}

/// `statuses` are MAL list statuses (`watching`, `plan_to_watch`, ...); an empty slice reads the whole list.
pub trait ListProvider {
    fn fetch_list(
        &self,
        username: &str,
        statuses: &[String],
        deadline: &Deadline,
    ) -> Result<Vec<ListEntry>>;
}

/// One result of a title search (manual adds).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaHit {
    pub anilist_id: u32,
    pub mal_id: Option<u32>,
    pub title_romaji: Option<String>,
    pub title_english: Option<String>,
    pub status: MediaStatus,
    pub format: Option<String>,
    pub episodes: Option<i32>,
}

/// `min_episode`: episodes below it are not wanted and the client stops reading the schedule once
/// it has passed it. `None` means "from the next episode that airs" (nothing if none is scheduled).
pub trait ScheduleProvider {
    fn find_by_mal_id(
        &self,
        mal_id: u32,
        min_episode: Option<i32>,
        deadline: &Deadline,
    ) -> Result<Option<ShowSchedule>>;

    fn find_by_anilist_id(
        &self,
        anilist_id: u32,
        min_episode: Option<i32>,
        deadline: &Deadline,
    ) -> Result<Option<ShowSchedule>>;

    fn search_title(&self, query: &str, deadline: &Deadline) -> Result<Vec<MediaHit>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_titles_are_ordered_trimmed_and_unique() {
        let titles = ShowTitles {
            romaji: Some("Sousou no Frieren".into()),
            english: Some(" Frieren: Beyond Journey's End ".into()),
            native: Some("葬送のフリーレン".into()),
            synonyms: vec!["Frieren".into(), "Sousou no Frieren".into(), "  ".into()],
        };
        assert_eq!(
            titles.all(),
            vec![
                "Sousou no Frieren",
                "Frieren: Beyond Journey's End",
                "Frieren",
                "葬送のフリーレン"
            ]
        );
        assert!(ShowTitles::default().all().is_empty());
    }

    #[test]
    fn media_statuses_map_and_keep_unknown_values() {
        assert_eq!(
            MediaStatus::from_anilist("RELEASING"),
            MediaStatus::Releasing
        );
        assert_eq!(MediaStatus::from_anilist("FINISHED"), MediaStatus::Finished);
        assert_eq!(
            MediaStatus::from_anilist("NOT_YET_RELEASED"),
            MediaStatus::NotYetReleased
        );
        assert_eq!(
            MediaStatus::from_anilist("CANCELLED"),
            MediaStatus::Cancelled
        );
        assert_eq!(MediaStatus::from_anilist("HIATUS"), MediaStatus::Hiatus);
        assert_eq!(
            MediaStatus::from_anilist("NEW"),
            MediaStatus::Other("NEW".into())
        );
        assert_eq!(
            MediaStatus::from_mal("currently_airing"),
            MediaStatus::Releasing
        );
        assert_eq!(
            MediaStatus::from_mal("finished_airing"),
            MediaStatus::Finished
        );
        assert_eq!(
            MediaStatus::from_mal("not_yet_aired"),
            MediaStatus::NotYetReleased
        );
        assert_eq!(MediaStatus::from_mal("x"), MediaStatus::Other("x".into()));
    }

    #[test]
    fn list_statuses_map_and_keep_unknown_values() {
        assert_eq!(ListStatus::from_mal("watching"), ListStatus::Watching);
        assert_eq!(ListStatus::from_mal("completed"), ListStatus::Completed);
        assert_eq!(ListStatus::from_mal("on_hold"), ListStatus::OnHold);
        assert_eq!(ListStatus::from_mal("dropped"), ListStatus::Dropped);
        assert_eq!(
            ListStatus::from_mal("plan_to_watch"),
            ListStatus::PlanToWatch
        );
        assert_eq!(
            ListStatus::from_mal("rewatching"),
            ListStatus::Other("rewatching".into())
        );
    }
}
