use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};

use super::ratelimit::{Pacer, Sleeper, ThreadSleeper};
use super::{MediaHit, MediaStatus, ScheduleProvider, ShowSchedule, ShowTitles};
use crate::clock::Clock;
use crate::deadline::Deadline;
use crate::error::{Error, Result};
use crate::http::{Http, HttpResponse};

pub const ENDPOINT: &str = "https://graphql.anilist.co";

/// D6: work to 30 requests a minute, and slower if the service advertises less.
const MIN_SPACING: Duration = Duration::from_millis(2_000);
const DEFAULT_RETRY_AFTER: Duration = Duration::from_secs(60);
/// 10 pages of 50 are 500 episodes; more than that is not read in one refresh.
const MAX_SCHEDULE_PAGES: u32 = 10;
/// Episodes that air together can be this many (a batch drop of two cours).
const MAX_TIE_SPAN: i32 = 26;

const MEDIA_QUERY: &str = "query ($idMal: Int, $id: Int) { Media(idMal: $idMal, id: $id, type: ANIME) { \
    id idMal title { romaji english native } synonyms status format episodes \
    nextAiringEpisode { episode airingAt } } }";

const SCHEDULE_QUERY: &str = "query ($mediaId: Int, $page: Int) { Page(page: $page, perPage: 50) { \
    pageInfo { currentPage lastPage hasNextPage } \
    airingSchedules(mediaId: $mediaId, sort: TIME_DESC) { episode airingAt } } }";

const SEARCH_QUERY: &str = "query ($q: String) { Page(perPage: 5) { \
    media(search: $q, type: ANIME, sort: SEARCH_MATCH) { \
    id idMal title { romaji english } status format episodes } } }";

#[derive(Deserialize)]
struct MediaReply {
    #[serde(rename = "Media")]
    media: Option<Media>,
}

#[derive(Deserialize)]
struct Media {
    id: u32,
    #[serde(rename = "idMal")]
    id_mal: Option<u32>,
    title: Title,
    synonyms: Option<Vec<String>>,
    status: Option<String>,
    format: Option<String>,
    episodes: Option<i32>,
    #[serde(rename = "nextAiringEpisode")]
    next: Option<Airing>,
}

#[derive(Deserialize, Default)]
struct Title {
    romaji: Option<String>,
    english: Option<String>,
    native: Option<String>,
}

#[derive(Deserialize)]
struct Airing {
    episode: i32,
    #[serde(rename = "airingAt")]
    airing_at: i64,
}

#[derive(Deserialize)]
struct ScheduleReply {
    #[serde(rename = "Page")]
    page: SchedulePage,
}

#[derive(Deserialize)]
struct SchedulePage {
    #[serde(rename = "pageInfo")]
    info: PageInfo,
    #[serde(rename = "airingSchedules")]
    nodes: Vec<Airing>,
}

#[derive(Deserialize)]
struct PageInfo {
    #[serde(rename = "hasNextPage")]
    has_next: bool,
}

#[derive(Deserialize)]
struct SearchReply {
    #[serde(rename = "Page")]
    page: SearchPage,
}

#[derive(Deserialize)]
struct SearchPage {
    media: Vec<SearchMedia>,
}

#[derive(Deserialize)]
struct SearchMedia {
    id: u32,
    #[serde(rename = "idMal")]
    id_mal: Option<u32>,
    title: Title,
    status: Option<String>,
    format: Option<String>,
    episodes: Option<i32>,
}

/// The AniList GraphQL client (D6). Requests are paced, honour `429` and `Retry-After` within the
/// deadline, and read a schedule newest first, stopping at the lowest episode wanted.
pub struct AniListClient {
    http: Http,
    endpoint: String,
    pacer: Pacer,
    sleeper: Arc<dyn Sleeper>,
}

impl AniListClient {
    pub fn new(
        endpoint: &str,
        user_agent: &str,
        clock: Arc<dyn Clock>,
        sleeper: Arc<dyn Sleeper>,
    ) -> AniListClient {
        AniListClient {
            http: Http::new(user_agent),
            endpoint: endpoint.to_string(),
            pacer: Pacer::new(clock, sleeper.clone(), MIN_SPACING),
            sleeper,
        }
    }

    pub fn production(user_agent: &str, clock: Arc<dyn Clock>) -> AniListClient {
        AniListClient::new(ENDPOINT, user_agent, clock, Arc::new(ThreadSleeper))
    }

    /// Sends one query and returns its `data`. A GraphQL `404` becomes `Error::NotFound`.
    fn request(&self, query: &str, variables: Value, deadline: &Deadline) -> Result<Value> {
        let body = json!({ "query": query, "variables": variables }).to_string();
        let mut waited_once = false;
        loop {
            self.pacer.acquire(deadline)?;
            let response = self.http.post_json(
                &self.endpoint,
                &[("Accept", "application/json")],
                &body,
                deadline,
            )?;
            self.learn_limit(&response);

            if response.status == 429 {
                let retry_after = retry_after(&response);
                if waited_once || retry_after > deadline.remaining() {
                    return Err(Error::RateLimited { retry_after });
                }
                self.sleeper.sleep(retry_after);
                waited_once = true;
                continue;
            }
            if response.status >= 500 {
                return Err(Error::network(
                    format!("AniList answered HTTP {}", response.status),
                    true,
                ));
            }
            return parse_reply(&response);
        }
    }

    fn learn_limit(&self, response: &HttpResponse) {
        let advertised = response
            .header("x-ratelimit-limit")
            .and_then(|v| v.trim().parse::<u32>().ok())
            .filter(|n| *n > 0);
        if let Some(limit) = advertised {
            self.pacer
                .set_spacing(Pacer::spacing_for(limit).max(MIN_SPACING));
        }
    }

    fn lookup(
        &self,
        variables: Value,
        min_episode: Option<i32>,
        deadline: &Deadline,
    ) -> Result<Option<ShowSchedule>> {
        let data = match self.request(MEDIA_QUERY, variables, deadline) {
            Ok(data) => data,
            Err(Error::NotFound(_)) => return Ok(None),
            Err(e) => return Err(e),
        };
        let reply: MediaReply = from_data(data)?;
        let Some(media) = reply.media else {
            return Ok(None);
        };

        let next_airing = media.next.as_ref().map(|n| (n.episode, n.airing_at));
        let wanted_from = min_episode.or(next_airing.map(|(episode, _)| episode));
        let episodes = match wanted_from {
            Some(from) => self.schedule(media.id, from, deadline)?,
            None => Vec::new(),
        };

        Ok(Some(ShowSchedule {
            anilist_id: media.id,
            mal_id: media.id_mal,
            titles: ShowTitles {
                romaji: media.title.romaji,
                english: media.title.english,
                native: media.title.native,
                synonyms: media.synonyms.unwrap_or_default(),
            },
            status: media
                .status
                .as_deref()
                .map(MediaStatus::from_anilist)
                .unwrap_or(MediaStatus::Other(String::new())),
            format: media.format,
            total_episodes: media.episodes,
            next_airing,
            episodes,
        }))
    }

    /// Reads the schedule newest first and stops once an episode below `from` shows up. Episodes
    /// that air together (a double premiere) come back in ascending order inside their tie, so when a
    /// page ends on an episode below `from`, one more page is read in case the tie continues.
    fn schedule(&self, media_id: u32, from: i32, deadline: &Deadline) -> Result<Vec<(i32, i64)>> {
        let mut found: BTreeMap<i32, i64> = BTreeMap::new();
        let mut took_extra_page = false;
        for page in 1..=MAX_SCHEDULE_PAGES {
            let data = self.request(
                SCHEDULE_QUERY,
                json!({ "mediaId": media_id, "page": page }),
                deadline,
            )?;
            let reply: ScheduleReply = from_data(data)?;
            let mut passed = false;
            for node in &reply.page.nodes {
                if node.episode >= from {
                    found.insert(node.episode, node.airing_at);
                } else {
                    passed = true;
                }
            }
            let ends_below = reply
                .page
                .nodes
                .last()
                .is_some_and(|n| n.episode < from && from - n.episode <= MAX_TIE_SPAN);
            let may_continue_a_tie =
                passed && ends_below && reply.page.info.has_next && !took_extra_page;
            if may_continue_a_tie {
                took_extra_page = true;
                continue;
            }
            if passed || !reply.page.info.has_next {
                return Ok(found.into_iter().collect());
            }
        }
        Err(Error::Api(format!(
            "the schedule of AniList show {media_id} has more than {MAX_SCHEDULE_PAGES} pages of episodes from episode {from} on"
        )))
    }
}

impl ScheduleProvider for AniListClient {
    fn find_by_mal_id(
        &self,
        mal_id: u32,
        min_episode: Option<i32>,
        deadline: &Deadline,
    ) -> Result<Option<ShowSchedule>> {
        self.lookup(json!({ "idMal": mal_id }), min_episode, deadline)
    }

    fn find_by_anilist_id(
        &self,
        anilist_id: u32,
        min_episode: Option<i32>,
        deadline: &Deadline,
    ) -> Result<Option<ShowSchedule>> {
        self.lookup(json!({ "id": anilist_id }), min_episode, deadline)
    }

    fn search_title(&self, query: &str, deadline: &Deadline) -> Result<Vec<MediaHit>> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let data = self.request(SEARCH_QUERY, json!({ "q": query }), deadline)?;
        let reply: SearchReply = from_data(data)?;
        Ok(reply
            .page
            .media
            .into_iter()
            .map(|m| MediaHit {
                anilist_id: m.id,
                mal_id: m.id_mal,
                title_romaji: m.title.romaji,
                title_english: m.title.english,
                status: m
                    .status
                    .as_deref()
                    .map(MediaStatus::from_anilist)
                    .unwrap_or(MediaStatus::Other(String::new())),
                format: m.format,
                episodes: m.episodes,
            })
            .collect())
    }
}

fn retry_after(response: &HttpResponse) -> Duration {
    response
        .header("retry-after")
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(Duration::from_secs)
        .unwrap_or(DEFAULT_RETRY_AFTER)
}

fn from_data<T: for<'de> Deserialize<'de>>(data: Value) -> Result<T> {
    serde_json::from_value(data)
        .map_err(|e| Error::Api(format!("unexpected AniList response: {e}")))
}

/// Turns an answer into its `data`, or into the error its `errors` describe.
fn parse_reply(response: &HttpResponse) -> Result<Value> {
    let json: Value = serde_json::from_str(&response.body).map_err(|e| {
        Error::Api(format!(
            "malformed AniList response (HTTP {}): {e}",
            response.status
        ))
    })?;
    if let Some(first) = json
        .get("errors")
        .and_then(Value::as_array)
        .and_then(|errors| errors.first())
    {
        let message = first
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("unknown error");
        let status = first.get("status").and_then(Value::as_i64);
        return Err(if status == Some(404) {
            Error::NotFound(message.to_string())
        } else {
            Error::Api(format!("AniList: {message}"))
        });
    }
    match json.get("data") {
        Some(data) if !data.is_null() => Ok(data.clone()),
        _ => Err(Error::Api(format!(
            "AniList answered HTTP {} without data",
            response.status
        ))),
    }
}

#[cfg(test)]
mod tests;
