use std::time::Duration;

use crate::config::ConfigError;
use crate::store::StoreError;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Store(#[from] StoreError),
    /// `unreachable` marks a transport failure (no connection, DNS, stalled); a bad HTTP answer is not.
    #[error("network error: {message}")]
    Network {
        message: String,
        retryable: bool,
        unreachable: bool,
    },
    /// The service asked us to slow down; `retry_after` is how long it said to wait.
    #[error("rate limited: retry after {} s", .retry_after.as_secs())]
    RateLimited { retry_after: Duration },
    /// The deadline ran out before the work could finish. Not a failure of the service.
    #[error("ran out of time")]
    Interrupted,
    #[error("API error: {0}")]
    Api(String),
    #[error("qBittorrent error: {0}")]
    Qbit(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn network(message: impl Into<String>, retryable: bool) -> Error {
        Error::Network {
            message: message.into(),
            retryable,
            unreachable: false,
        }
    }

    pub fn unreachable(message: impl Into<String>) -> Error {
        Error::Network {
            message: message.into(),
            retryable: true,
            unreachable: true,
        }
    }

    /// Whether trying again later can succeed without anything changing.
    pub fn is_retryable(&self) -> bool {
        matches!(
            self,
            Error::Network {
                retryable: true,
                ..
            } | Error::RateLimited { .. }
                | Error::Interrupted
        )
    }

    /// No connection at all (D8: this, like a `429`, sets the global backoff).
    pub fn is_unreachable(&self) -> bool {
        matches!(
            self,
            Error::Network {
                unreachable: true,
                ..
            }
        )
    }

    pub fn retry_after(&self) -> Option<Duration> {
        match self {
            Error::RateLimited { retry_after } => Some(*retry_after),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_errors_that_can_pass_by_themselves_are_retryable() {
        assert!(Error::network("timeout", true).is_retryable());
        assert!(Error::unreachable("no route").is_retryable());
        assert!(
            Error::RateLimited {
                retry_after: Duration::from_secs(5)
            }
            .is_retryable()
        );
        assert!(Error::Interrupted.is_retryable());
        assert!(!Error::network("bad certificate", false).is_retryable());
        assert!(!Error::Api("nope".into()).is_retryable());
        assert!(!Error::Qbit("login".into()).is_retryable());
        assert!(!Error::NotFound("x".into()).is_retryable());
        assert!(!Error::Other("x".into()).is_retryable());
    }

    #[test]
    fn unreachable_and_rate_limits_are_told_apart() {
        assert!(Error::unreachable("dns").is_unreachable());
        assert!(!Error::network("HTTP 503", true).is_unreachable());
        assert!(!Error::Interrupted.is_unreachable());
        let limited = Error::RateLimited {
            retry_after: Duration::from_secs(30),
        };
        assert_eq!(limited.retry_after(), Some(Duration::from_secs(30)));
        assert_eq!(Error::Interrupted.retry_after(), None);
        assert_eq!(limited.to_string(), "rate limited: retry after 30 s");
    }

    #[test]
    fn lower_level_errors_convert_and_keep_their_message() {
        let e: Error = ConfigError::Parse("bad toml".into()).into();
        assert!(matches!(e, Error::Config(_)));
        assert_eq!(e.to_string(), "bad toml");
        let e: Error = StoreError::NotFound("show 3".into()).into();
        assert!(matches!(e, Error::Store(_)));
        assert!(e.to_string().contains("show 3"));
    }
}
