use std::time::Duration;

use crate::deadline::Deadline;
use crate::error::{Error, Result};

/// D2: connect 10 s, read 20 s, and an overall limit per request that the tick budget can shorten.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const READ_TIMEOUT: Duration = Duration::from_secs(20);
const REQUEST_LIMIT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    /// Header names are lower-cased.
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl HttpResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        let name = name.to_ascii_lowercase();
        self.headers
            .iter()
            .find(|(k, _)| *k == name)
            .map(|(_, v)| v.as_str())
    }
}

/// A synchronous HTTP client (D2). Every call takes the deadline and is cut short by it; an HTTP
/// status other than success is returned as a response, never as an error, so callers can read the
/// `Retry-After` header of a `429`.
pub struct Http {
    agent: ureq::Agent,
}

impl Http {
    pub fn new(user_agent: &str) -> Http {
        let config = ureq::Agent::config_builder()
            .user_agent(user_agent)
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_per_read(Some(READ_TIMEOUT))
            .http_status_as_error(false)
            .build();
        Http {
            agent: ureq::Agent::new_with_config(config),
        }
    }

    pub fn get(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        deadline: &Deadline,
    ) -> Result<HttpResponse> {
        let limit = request_limit(deadline)?;
        let mut request = self
            .agent
            .get(url)
            .config()
            .timeout_global(Some(limit))
            .build();
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        finish(request.call(), deadline, limit)
    }

    pub fn post_json(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        body: &str,
        deadline: &Deadline,
    ) -> Result<HttpResponse> {
        let limit = request_limit(deadline)?;
        let mut request = self
            .agent
            .post(url)
            .config()
            .timeout_global(Some(limit))
            .build()
            .header("Content-Type", "application/json");
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        finish(request.send(body.as_bytes()), deadline, limit)
    }
}

fn request_limit(deadline: &Deadline) -> Result<Duration> {
    let limit = deadline.cap(REQUEST_LIMIT);
    if limit.is_zero() {
        return Err(Error::Interrupted);
    }
    Ok(limit)
}

fn finish(
    result: std::result::Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    deadline: &Deadline,
    limit: Duration,
) -> Result<HttpResponse> {
    let mut response = result.map_err(|e| map_error(e, deadline, limit))?;
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|v| (name.as_str().to_ascii_lowercase(), v.to_string()))
        })
        .collect();
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|e| map_error(e, deadline, limit))?;
    Ok(HttpResponse {
        status,
        headers,
        body,
    })
}

fn map_error(error: ureq::Error, deadline: &Deadline, limit: Duration) -> Error {
    match error {
        ureq::Error::Timeout(_) => {
            if deadline.expired() || limit < REQUEST_LIMIT {
                Error::Interrupted
            } else {
                Error::network("the server did not answer in time", true)
            }
        }
        ureq::Error::HostNotFound => Error::unreachable("the host name could not be resolved"),
        ureq::Error::ConnectionFailed => Error::unreachable("the connection failed"),
        ureq::Error::Io(e) => match e.kind() {
            std::io::ErrorKind::ConnectionRefused
            | std::io::ErrorKind::NotConnected
            | std::io::ErrorKind::AddrNotAvailable
            | std::io::ErrorKind::HostUnreachable
            | std::io::ErrorKind::NetworkUnreachable
            | std::io::ErrorKind::NetworkDown => Error::unreachable(format!("cannot connect: {e}")),
            _ => Error::network(format!("connection problem: {e}"), true),
        },
        ureq::Error::Tls(message) => Error::network(format!("TLS problem: {message}"), false),
        other => Error::network(other.to_string(), false),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Instant;

    use httpmock::Method::{GET, POST};
    use httpmock::MockServer;

    use super::*;
    use crate::clock::FakeClock;

    fn deadline(secs: u64) -> Deadline {
        Deadline::new(Arc::new(FakeClock::new(1_000)), Duration::from_secs(secs))
    }

    #[test]
    fn a_get_returns_status_headers_and_body() {
        let server = MockServer::start();
        let mock = server.mock(|when, then| {
            when.method(GET)
                .path("/hello")
                .header("user-agent", "nyaawatch-test/1.0")
                .header("x-extra", "yes");
            then.status(200)
                .header("Content-Type", "text/plain")
                .header("X-RateLimit-Limit", "30")
                .body("hello");
        });
        let http = Http::new("nyaawatch-test/1.0");
        let response = http
            .get(&server.url("/hello"), &[("X-Extra", "yes")], &deadline(60))
            .unwrap();
        mock.assert();
        assert_eq!(response.status, 200);
        assert_eq!(response.body, "hello");
        assert_eq!(response.header("x-ratelimit-limit"), Some("30"));
        assert_eq!(response.header("X-RateLimit-Limit"), Some("30"));
        assert_eq!(response.header("nope"), None);
    }

    #[test]
    fn a_post_sends_the_body_as_json() {
        let server = MockServer::start();
        let mock = server.mock(|when, then| {
            when.method(POST)
                .path("/")
                .header("content-type", "application/json")
                .body("{\"a\":1}");
            then.status(200).body("{}");
        });
        let response = Http::new("t")
            .post_json(&server.url("/"), &[], "{\"a\":1}", &deadline(60))
            .unwrap();
        mock.assert();
        assert_eq!(response.status, 200);
    }

    #[test]
    fn error_statuses_are_responses_not_errors() {
        let server = MockServer::start();
        server.mock(|when, then| {
            when.method(GET).path("/limited");
            then.status(429)
                .header("Retry-After", "42")
                .body("slow down");
        });
        let response = Http::new("t")
            .get(&server.url("/limited"), &[], &deadline(60))
            .unwrap();
        assert_eq!(response.status, 429);
        assert_eq!(response.header("retry-after"), Some("42"));
        assert_eq!(response.body, "slow down");
    }

    #[test]
    fn an_expired_deadline_makes_no_request() {
        let server = MockServer::start();
        let mock = server.mock(|when, then| {
            when.method(GET).path("/never");
            then.status(200);
        });
        let clock = Arc::new(FakeClock::new(1_000));
        let d = Deadline::new(clock.clone(), Duration::from_secs(5));
        clock.advance(10);
        let err = Http::new("t")
            .get(&server.url("/never"), &[], &d)
            .unwrap_err();
        assert!(matches!(err, Error::Interrupted), "{err:?}");
        mock.assert_calls(0);
    }

    #[test]
    fn a_stalled_server_is_cut_short_by_the_deadline() {
        let server = MockServer::start();
        server.mock(|when, then| {
            when.method(GET).path("/slow");
            then.status(200).delay(Duration::from_secs(5));
        });
        let started = Instant::now();
        let err = Http::new("t")
            .get(&server.url("/slow"), &[], &deadline(1))
            .unwrap_err();
        assert!(matches!(err, Error::Interrupted), "{err:?}");
        assert!(
            started.elapsed() < Duration::from_secs(4),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_refused_connection_is_unreachable() {
        let err = Http::new("t")
            .get("http://127.0.0.1:1/", &[], &deadline(30))
            .unwrap_err();
        assert!(err.is_unreachable(), "{err:?}");
        assert!(err.is_retryable());
    }
}
