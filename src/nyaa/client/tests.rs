use std::sync::Arc;
use std::time::Duration;

use httpmock::Method::GET;
use httpmock::MockServer;

use super::*;
use crate::clock::FakeClock;
use crate::providers::ratelimit::FakeSleeper;

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

struct Rig {
    client: NyaaClient,
    clock: Arc<FakeClock>,
    sleeper: Arc<FakeSleeper>,
}

fn rig(server: &MockServer) -> Rig {
    let clock = Arc::new(FakeClock::new(1_800_000_000));
    let sleeper = Arc::new(FakeSleeper::new(clock.clone()));
    let client = NyaaClient::new(
        &server.url("/"),
        "1_2",
        "nyaawatch-test/1.0",
        clock.clone(),
        sleeper.clone(),
    );
    Rig {
        client,
        clock,
        sleeper,
    }
}

fn deadline(rig: &Rig, secs: u64) -> Deadline {
    Deadline::new(rig.clock.clone(), Duration::from_secs(secs))
}

fn query() -> SearchQuery {
    SearchQuery {
        titles: vec![
            "Tensei shitara Ken deshita".into(),
            "Reincarnated as a Sword".into(),
        ],
        resolution: "1080p".into(),
        ..SearchQuery::default()
    }
}

#[test]
fn a_search_sends_the_documented_request_and_parses_the_feed() {
    let server = MockServer::start();
    let mock = server.mock(|when, then| {
        when.method(GET)
            .path("/")
            .query_param("page", "rss")
            .query_param(
                "q",
                "(\"Tensei shitara Ken deshita\"|\"Reincarnated as a Sword\") 1080p",
            )
            .query_param("c", "1_2")
            .query_param("f", "0")
            .query_param_missing("s")
            .query_param_missing("o")
            .header("user-agent", "nyaawatch-test/1.0");
        then.status(200)
            .header("Content-Type", "application/rss+xml")
            .body(fixture("nyaa_rss_sample.xml"));
    });
    let rig = rig(&server);

    let releases = rig.client.search(&query(), &deadline(&rig, 240)).unwrap();

    mock.assert_calls(1);
    assert_eq!(releases.len(), 10);
    assert!(releases.iter().any(|r| r.title.starts_with("[Judas]")));
}

#[test]
fn trusted_only_and_the_category_reach_the_request() {
    let server = MockServer::start();
    let mock = server.mock(|when, then| {
        when.method(GET)
            .path("/")
            .query_param("f", "2")
            .query_param("c", "1_4");
        then.status(200).body(fixture("nyaa_rss_tags.xml"));
    });
    let clock = Arc::new(FakeClock::new(0));
    let sleeper = Arc::new(FakeSleeper::new(clock.clone()));
    let client = NyaaClient::new(&server.url("/"), "1_4", "ua", clock.clone(), sleeper);
    let mut q = query();
    q.trusted_only = true;
    let releases = client
        .search(&q, &Deadline::new(clock, Duration::from_secs(60)))
        .unwrap();
    mock.assert_calls(1);
    assert_eq!(releases.len(), 8);
}

#[test]
fn the_client_is_built_from_the_config() {
    let server = MockServer::start();
    let mock = server.mock(|when, then| {
        when.method(GET)
            .path("/")
            .query_param("c", "1_2")
            .header("user-agent", "nyaawatch/0.1 (personal use)");
        then.status(200).body(fixture("nyaa_rss_sample.xml"));
    });
    let mut config = Config::default();
    config.nyaa.base_url = server.url("/");
    let clock: Arc<dyn Clock> = Arc::new(FakeClock::new(0));
    let client = NyaaClient::from_config(&config, clock.clone());
    let releases = client
        .search(&query(), &Deadline::new(clock, Duration::from_secs(60)))
        .unwrap();
    assert_eq!(releases.len(), 10);
    mock.assert_calls(1);
}

#[test]
fn a_maintenance_page_is_an_api_error() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/");
        then.status(200)
            .header("Content-Type", "text/html")
            .body("<!DOCTYPE html><html><body>Nyaa is down for maintenance</body></html>");
    });
    let rig = rig(&server);
    let err = rig
        .client
        .search(&query(), &deadline(&rig, 240))
        .unwrap_err();
    assert!(
        matches!(&err, Error::Api(m) if m.contains("web page")),
        "{err:?}"
    );
    assert!(!err.is_retryable());
}

#[test]
fn a_server_error_is_retryable_and_not_unreachable() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/");
        then.status(503).body("");
    });
    let rig = rig(&server);
    let err = rig
        .client
        .search(&query(), &deadline(&rig, 240))
        .unwrap_err();
    assert!(err.is_retryable() && !err.is_unreachable(), "{err:?}");
}

#[test]
fn other_error_statuses_are_api_errors() {
    for status in [400u16, 403, 404, 418] {
        let server = MockServer::start();
        server.mock(|when, then| {
            when.method(GET).path("/");
            then.status(status).body("no");
        });
        let rig = rig(&server);
        let err = rig
            .client
            .search(&query(), &deadline(&rig, 240))
            .unwrap_err();
        assert!(
            matches!(&err, Error::Api(m) if m.contains(&status.to_string())),
            "{status}: {err:?}"
        );
    }
}

#[test]
fn a_429_with_a_long_retry_after_is_returned_without_sleeping() {
    let server = MockServer::start();
    let mock = server.mock(|when, then| {
        when.method(GET).path("/");
        then.status(429)
            .header("Retry-After", "600")
            .body("slow down");
    });
    let rig = rig(&server);
    let err = rig
        .client
        .search(&query(), &deadline(&rig, 240))
        .unwrap_err();
    assert_eq!(err.retry_after(), Some(Duration::from_secs(600)), "{err:?}");
    assert!(rig.sleeper.slept().is_empty());
    mock.assert_calls(1);
}

#[test]
fn a_short_429_is_slept_once_and_then_given_up_on() {
    let server = MockServer::start();
    let mock = server.mock(|when, then| {
        when.method(GET).path("/");
        then.status(429).header("Retry-After", "7").body("");
    });
    let rig = rig(&server);
    let err = rig
        .client
        .search(&query(), &deadline(&rig, 240))
        .unwrap_err();
    assert_eq!(err.retry_after(), Some(Duration::from_secs(7)));
    assert_eq!(rig.sleeper.slept(), vec![Duration::from_secs(7)]);
    mock.assert_calls(2);
}

#[test]
fn consecutive_searches_are_two_seconds_apart() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/");
        then.status(200).body(fixture("nyaa_rss_sample.xml"));
    });
    let rig = rig(&server);
    let d = deadline(&rig, 600);
    for _ in 0..3 {
        rig.client.search(&query(), &d).unwrap();
    }
    assert_eq!(
        rig.sleeper.slept(),
        vec![Duration::from_millis(2_000), Duration::from_millis(2_000)]
    );
}

#[test]
fn a_wait_that_does_not_fit_in_the_deadline_is_cut_short() {
    let server = MockServer::start();
    let mock = server.mock(|when, then| {
        when.method(GET).path("/");
        then.status(200).body(fixture("nyaa_rss_sample.xml"));
    });
    let rig = rig(&server);
    let d = deadline(&rig, 1);
    rig.client.search(&query(), &d).unwrap();
    let err = rig.client.search(&query(), &d).unwrap_err();
    assert!(matches!(err, Error::Interrupted), "{err:?}");
    mock.assert_calls(1);
}

#[test]
fn an_expired_deadline_sends_nothing() {
    let server = MockServer::start();
    let mock = server.mock(|when, then| {
        when.method(GET).path("/");
        then.status(200).body("");
    });
    let rig = rig(&server);
    let d = deadline(&rig, 5);
    rig.clock.advance(10);
    let err = rig.client.search(&query(), &d).unwrap_err();
    assert!(matches!(err, Error::Interrupted), "{err:?}");
    mock.assert_calls(0);
}

#[test]
fn a_search_without_a_usable_title_sends_nothing() {
    let server = MockServer::start();
    let mock = server.mock(|when, then| {
        when.method(GET);
        then.status(200).body("");
    });
    let rig = rig(&server);
    let q = SearchQuery {
        titles: vec!["葬送のフリーレン".into()],
        resolution: "1080p".into(),
        ..SearchQuery::default()
    };
    let err = rig.client.search(&q, &deadline(&rig, 240)).unwrap_err();
    assert!(
        matches!(&err, Error::Api(m) if m.contains("no usable title")),
        "{err:?}"
    );
    mock.assert_calls(0);
}

#[test]
fn an_unreachable_host_is_reported_as_no_connection() {
    let clock = Arc::new(FakeClock::new(0));
    let sleeper = Arc::new(FakeSleeper::new(clock.clone()));
    let client = NyaaClient::new("http://127.0.0.1:1", "1_2", "ua", clock.clone(), sleeper);
    let err = client
        .search(&query(), &Deadline::new(clock, Duration::from_secs(60)))
        .unwrap_err();
    assert!(err.is_unreachable(), "{err:?}");
}
