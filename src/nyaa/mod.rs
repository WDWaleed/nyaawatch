pub mod client;
pub mod feed;
pub mod matcher;
pub mod prefs;
pub mod query;
pub mod selector;

use crate::deadline::Deadline;
use crate::error::Result;

pub use feed::Release;
pub use query::SearchQuery;

/// Where releases come from (D9). One call is one request.
pub trait ReleaseSource {
    fn search(&self, query: &SearchQuery, deadline: &Deadline) -> Result<Vec<Release>>;
}
