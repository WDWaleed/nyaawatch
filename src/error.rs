use crate::config::ConfigError;
use crate::store::StoreError;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("network error: {message}")]
    Network { message: String, retryable: bool },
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
        }
    }

    /// Only network errors can be retried; everything else needs a change first.
    pub fn is_retryable(&self) -> bool {
        matches!(
            self,
            Error::Network {
                retryable: true,
                ..
            }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_flagged_network_errors_are_retryable() {
        assert!(Error::network("timeout", true).is_retryable());
        assert!(!Error::network("bad certificate", false).is_retryable());
        assert!(!Error::Api("nope".into()).is_retryable());
        assert!(!Error::Qbit("login".into()).is_retryable());
        assert!(!Error::NotFound("x".into()).is_retryable());
        assert!(!Error::Other("x".into()).is_retryable());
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
