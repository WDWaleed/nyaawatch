use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;

use super::ratelimit::{Pacer, Sleeper, ThreadSleeper, paced_send};
use super::{Broadcast, ListEntry, ListProvider, ListStatus, MediaStatus};
use crate::clock::Clock;
use crate::config::Mal;
use crate::deadline::Deadline;
use crate::error::{Error, Result};
use crate::http::{Http, HttpResponse};
use crate::paths::EnvLookup;

pub const API_BASE: &str = "https://api.myanimelist.net/v2";

/// D6: MAL publishes no limits, so requests are kept at least this far apart (at most 54 a minute).
const SPACING: Duration = Duration::from_millis(1_100);
const PAGE_SIZE: u32 = 100;
const MAX_PAGES: u32 = 50;
const LIST_FIELDS: &str = "list_status,num_episodes,status,alternative_titles";

#[derive(Deserialize)]
struct ListPage {
    data: Vec<ListItem>,
    #[serde(default)]
    paging: Paging,
}

#[derive(Deserialize, Default)]
struct Paging {
    next: Option<String>,
}

#[derive(Deserialize)]
struct ListItem {
    node: Node,
    list_status: Option<ItemStatus>,
}

#[derive(Deserialize)]
struct Node {
    id: u32,
    title: String,
    num_episodes: Option<i32>,
    status: Option<String>,
    alternative_titles: Option<AltTitles>,
}

#[derive(Deserialize, Default)]
struct AltTitles {
    en: Option<String>,
    #[serde(default)]
    synonyms: Vec<String>,
}

#[derive(Deserialize)]
struct ItemStatus {
    status: Option<String>,
    num_episodes_watched: Option<i32>,
}

#[derive(Deserialize)]
struct AnimeDetails {
    broadcast: Option<RawBroadcast>,
}

#[derive(Deserialize)]
struct RawBroadcast {
    day_of_the_week: Option<String>,
    start_time: Option<String>,
}

/// The official MyAnimeList API v2, read with a Client ID alone (D6, M2.1 notes). The Client ID is
/// an identifier, not a secret, but it is never logged, printed or included in an error.
pub struct MalClient {
    http: Http,
    base_url: String,
    client_id: String,
    pacer: Pacer,
    sleeper: Arc<dyn Sleeper>,
}

impl fmt::Debug for MalClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MalClient")
            .field("base_url", &self.base_url)
            .field("client_id", &"<hidden>")
            .finish()
    }
}

impl MalClient {
    pub fn new(
        base_url: &str,
        client_id: &str,
        user_agent: &str,
        clock: Arc<dyn Clock>,
        sleeper: Arc<dyn Sleeper>,
    ) -> MalClient {
        MalClient {
            http: Http::new(user_agent),
            base_url: base_url.trim_end_matches('/').to_string(),
            client_id: client_id.to_string(),
            pacer: Pacer::new(clock, sleeper.clone(), SPACING),
            sleeper,
        }
    }

    /// Builds the production client from `[mal]`: the Client ID comes from the variable named by
    /// `client_id_env` or from `client_id`.
    pub fn from_config(
        config: &Mal,
        env: EnvLookup,
        user_agent: &str,
        clock: Arc<dyn Clock>,
    ) -> Result<MalClient> {
        let client_id = config.client_id(env).ok_or_else(|| {
            Error::Api(missing_client_id_message(config.client_id_env.as_deref()))
        })?;
        Ok(MalClient::new(
            API_BASE,
            &client_id,
            user_agent,
            clock,
            Arc::new(ThreadSleeper),
        ))
    }

    fn get(&self, url: &str, deadline: &Deadline) -> Result<HttpResponse> {
        paced_send(
            &self.pacer,
            self.sleeper.as_ref(),
            deadline,
            || {
                self.http.get(
                    url,
                    &[
                        ("X-MAL-CLIENT-ID", self.client_id.as_str()),
                        ("Accept", "application/json"),
                    ],
                    deadline,
                )
            },
            |_| {},
        )
    }

    fn list_url(&self, username: &str, status: Option<&str>) -> String {
        let mut url = format!(
            "{}/users/{username}/animelist?fields={LIST_FIELDS}&nsfw=true&limit={PAGE_SIZE}",
            self.base_url
        );
        if let Some(status) = status {
            url.push_str("&status=");
            url.push_str(status);
        }
        url
    }

    /// Reads one status (or the whole list) page by page. The `next` link MAL returns is a complete
    /// address, but only its query is used, so the Client ID is never sent to any other host.
    fn read_sequence(
        &self,
        username: &str,
        status: Option<&str>,
        deadline: &Deadline,
        out: &mut Vec<ListEntry>,
    ) -> Result<()> {
        let mut url = self.list_url(username, status);
        for _ in 0..MAX_PAGES {
            let response = self.get(&url, deadline)?;
            check_status(&response, username)?;
            let page: ListPage = serde_json::from_str(&response.body)
                .map_err(|e| Error::Api(format!("unexpected answer from MyAnimeList: {e}")))?;
            out.extend(page.data.into_iter().map(entry_from));
            match page.paging.next {
                None => return Ok(()),
                Some(next) => {
                    let Some((_, query)) = next.split_once('?') else {
                        return Err(Error::Api(
                            "MyAnimeList sent a next-page link without a query".into(),
                        ));
                    };
                    url = format!("{}/users/{username}/animelist?{query}", self.base_url);
                }
            }
        }
        Err(Error::Api(format!(
            "the list of \"{username}\" has more than {MAX_PAGES} pages; refusing to read it all"
        )))
    }

    /// The weekly broadcast MAL lists for a show (JST), used only to suggest a manual schedule (D18).
    pub fn anime_broadcast(&self, mal_id: u32, deadline: &Deadline) -> Result<Option<Broadcast>> {
        let url = format!("{}/anime/{mal_id}?fields=broadcast", self.base_url);
        let response = self.get(&url, deadline)?;
        if response.status == 404 {
            return Ok(None);
        }
        check_status(&response, "")?;
        let details: AnimeDetails = serde_json::from_str(&response.body)
            .map_err(|e| Error::Api(format!("unexpected answer from MyAnimeList: {e}")))?;
        Ok(details.broadcast.and_then(|b| {
            let weekday = weekday_number(b.day_of_the_week.as_deref()?)?;
            let time = b.start_time?;
            Some(Broadcast { weekday, time })
        }))
    }
}

impl ListProvider for MalClient {
    fn fetch_list(
        &self,
        username: &str,
        statuses: &[String],
        deadline: &Deadline,
    ) -> Result<Vec<ListEntry>> {
        check_username(username)?;
        let mut entries = Vec::new();
        if statuses.is_empty() {
            self.read_sequence(username, None, deadline, &mut entries)?;
        } else {
            for status in statuses {
                self.read_sequence(username, Some(status), deadline, &mut entries)?;
            }
        }
        Ok(entries)
    }
}

fn missing_client_id_message(env_name: Option<&str>) -> String {
    match env_name {
        Some(name) => format!(
            "no MyAnimeList Client ID: set the environment variable {name}, or put client_id in [mal] of config.toml"
        ),
        None => "no MyAnimeList Client ID: put client_id in [mal] of config.toml".to_string(),
    }
}

fn check_username(username: &str) -> Result<()> {
    if username == "@me" {
        return Err(Error::Api(
            "\"@me\" needs a MyAnimeList login, which nyaawatch does not use; give your user name"
                .into(),
        ));
    }
    let valid = !username.is_empty()
        && username
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if valid {
        Ok(())
    } else {
        Err(Error::Api(format!(
            "\"{username}\" is not a MyAnimeList user name (letters, digits, - and _ only)"
        )))
    }
}

/// Maps the HTTP status to a message the owner can act on.
fn check_status(response: &HttpResponse, username: &str) -> Result<()> {
    let detail = serde_json::from_str::<Value>(&response.body)
        .ok()
        .and_then(|v| v.get("message").and_then(Value::as_str).map(str::to_string))
        .filter(|m| !m.is_empty());
    let with_detail = |text: &str| match &detail {
        Some(d) => format!("{text} ({d})"),
        None => text.to_string(),
    };
    match response.status {
        200..=299 => Ok(()),
        400 if detail
            .as_deref()
            .is_some_and(|d| d.to_lowercase().contains("client id")) =>
        {
            Err(Error::Api(
                "MyAnimeList rejected the Client ID; check it in your MAL API settings".into(),
            ))
        }
        400 => Err(Error::Api(with_detail("MyAnimeList rejected the request"))),
        401 => Err(Error::Api(
            "MyAnimeList wants a login for this request, which a Client ID cannot give".into(),
        )),
        403 => Err(Error::Api(format!(
            "MyAnimeList refused access to the list of \"{username}\": it is private (make it public in MAL's privacy settings) or the Client ID is wrong"
        ))),
        404 => Err(Error::NotFound(format!(
            "no MyAnimeList user named \"{username}\""
        ))),
        500..=599 => Err(Error::network(
            format!("MyAnimeList answered HTTP {}", response.status),
            true,
        )),
        other => Err(Error::Api(with_detail(&format!(
            "MyAnimeList answered HTTP {other}"
        )))),
    }
}

fn entry_from(item: ListItem) -> ListEntry {
    let alt = item.node.alternative_titles.unwrap_or_default();
    let status = item.list_status;
    ListEntry {
        mal_id: item.node.id,
        title: item.node.title,
        title_english: alt.en.filter(|t| !t.trim().is_empty()),
        synonyms: alt.synonyms,
        list_status: status
            .as_ref()
            .and_then(|s| s.status.as_deref())
            .map(ListStatus::from_mal)
            .unwrap_or(ListStatus::Other(String::new())),
        watched: status.and_then(|s| s.num_episodes_watched).unwrap_or(0),
        total: item.node.num_episodes.filter(|n| *n > 0),
        airing_status: item
            .node
            .status
            .as_deref()
            .map(MediaStatus::from_mal)
            .unwrap_or(MediaStatus::Other(String::new())),
    }
}

fn weekday_number(name: &str) -> Option<u8> {
    Some(match name.to_ascii_lowercase().as_str() {
        "monday" => 1,
        "tuesday" => 2,
        "wednesday" => 3,
        "thursday" => 4,
        "friday" => 5,
        "saturday" => 6,
        "sunday" => 7,
        _ => return None,
    })
}

#[cfg(test)]
mod tests;
