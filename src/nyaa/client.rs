use std::sync::Arc;
use std::time::Duration;

use super::ReleaseSource;
use super::feed::{Release, parse_feed};
use super::query::SearchQuery;
use crate::clock::Clock;
use crate::config::Config;
use crate::deadline::Deadline;
use crate::error::{Error, Result};
use crate::http::Http;
use crate::providers::ratelimit::{Pacer, Sleeper, ThreadSleeper, paced_send};

/// Hard rule 11: at least 2 s between requests to the same host.
const SPACING: Duration = Duration::from_millis(2_000);

/// Reads Nyaa's RSS feed (D9). Requests are spaced 2 s apart, honour `Retry-After`, and never
/// outlast the deadline.
pub struct NyaaClient {
    http: Http,
    base_url: String,
    category: String,
    pacer: Pacer,
    sleeper: Arc<dyn Sleeper>,
}

impl NyaaClient {
    pub fn new(
        base_url: &str,
        category: &str,
        user_agent: &str,
        clock: Arc<dyn Clock>,
        sleeper: Arc<dyn Sleeper>,
    ) -> NyaaClient {
        NyaaClient {
            http: Http::new(user_agent),
            base_url: base_url.trim_end_matches('/').to_string(),
            category: category.to_string(),
            pacer: Pacer::new(clock, sleeper.clone(), SPACING),
            sleeper,
        }
    }

    /// The production client for `[nyaa]` and `[general].user_agent`.
    pub fn from_config(config: &Config, clock: Arc<dyn Clock>) -> NyaaClient {
        NyaaClient::new(
            &config.nyaa.base_url,
            &config.nyaa.category,
            &config.general.user_agent,
            clock,
            Arc::new(ThreadSleeper),
        )
    }
}

impl ReleaseSource for NyaaClient {
    fn search(&self, query: &SearchQuery, deadline: &Deadline) -> Result<Vec<Release>> {
        let url = query
            .url(&self.base_url, &self.category)
            .ok_or_else(|| Error::Api("there is no usable title to search for".into()))?;
        let response = paced_send(
            &self.pacer,
            self.sleeper.as_ref(),
            deadline,
            || {
                self.http.get(
                    &url,
                    &[("Accept", "application/rss+xml, application/xml")],
                    deadline,
                )
            },
            |_| {},
        )?;
        match response.status {
            200..=299 => parse_feed(&response.body),
            500..=599 => Err(Error::network(
                format!("Nyaa answered HTTP {}", response.status),
                true,
            )),
            other => Err(Error::Api(format!("Nyaa answered HTTP {other}"))),
        }
    }
}

#[cfg(test)]
mod tests;
