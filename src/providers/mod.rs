pub mod anilist;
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
    }
}
