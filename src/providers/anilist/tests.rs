use std::sync::{Arc, Mutex};
use std::time::Duration;

use httpmock::Method::POST;
use httpmock::{Mock, MockServer};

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

/// Servers come from httpmock's pool of 25 and go back when dropped, so they must not be leaked,
/// except in the one test whose sleeper closure needs a 'static server.
fn server() -> MockServer {
    MockServer::start()
}

fn leaked_server() -> &'static MockServer {
    Box::leak(Box::new(MockServer::start()))
}

/// Runs a hook the first time it is asked to sleep, then behaves like the fake sleeper.
struct HookSleeper {
    inner: FakeSleeper,
    hook: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Sleeper for HookSleeper {
    fn sleep(&self, duration: Duration) {
        self.inner.sleep(duration);
        if let Some(hook) = self.hook.lock().unwrap().take() {
            hook();
        }
    }
}

struct Rig {
    client: AniListClient,
    clock: Arc<FakeClock>,
    sleeper: Arc<FakeSleeper>,
}

fn rig(server: &MockServer) -> Rig {
    let clock = Arc::new(FakeClock::new(1_800_000_000));
    let sleeper = Arc::new(FakeSleeper::new(clock.clone()));
    let client = AniListClient::new(
        &server.url("/"),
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

fn media_mock<'a>(server: &'a MockServer, name: &str, status: u16) -> Mock<'a> {
    let body = fixture(name);
    server.mock(|when, then| {
        when.method(POST)
            .path("/")
            .body_includes("nextAiringEpisode");
        then.status(status)
            .header("Content-Type", "application/json")
            .body(body);
    })
}

fn schedule_mock<'a>(server: &'a MockServer, page: u32, name: &str) -> Mock<'a> {
    let body = fixture(name);
    let marker = format!("\"page\":{page}");
    server.mock(|when, then| {
        when.method(POST)
            .path("/")
            .body_includes("airingSchedules")
            .body_includes(&marker);
        then.status(200)
            .header("Content-Type", "application/json")
            .body(body);
    })
}

#[test]
fn a_lookup_by_mal_id_returns_titles_status_and_the_whole_schedule() {
    let owner = server();
    let server = &owner;
    let media = media_mock(server, "anilist_media_kusuriya3.json", 200);
    let schedule = schedule_mock(server, 1, "anilist_schedule_kusuriya3.json");
    let rig = rig(server);

    let show = rig
        .client
        .find_by_mal_id(61987, Some(1), &deadline(&rig, 240))
        .unwrap()
        .unwrap();

    media.assert_calls(1);
    schedule.assert_calls(1);
    assert_eq!(show.anilist_id, 195516);
    assert_eq!(show.mal_id, Some(61987));
    assert_eq!(show.status, MediaStatus::Releasing);
    assert_eq!(show.format.as_deref(), Some("TV"));
    assert_eq!(show.total_episodes, Some(12));
    assert_eq!(
        show.titles.romaji.as_deref(),
        Some("Kusuriya no Hitorigoto 3rd Season")
    );
    assert_eq!(
        show.titles.english.as_deref(),
        Some("The Apothecary Diaries Season 3")
    );
    assert!(show.titles.native.is_some());
    assert_eq!(show.next_airing, Some((12, 1_797_602_400)));
    let numbers: Vec<i32> = show.episodes.iter().map(|e| e.0).collect();
    assert_eq!(numbers, (1..=12).collect::<Vec<_>>(), "ascending");
    assert_eq!(show.episodes[0], (1, 1_790_949_600));
    assert_eq!(show.episodes[11], (12, 1_797_602_400));
}

#[test]
fn without_a_minimum_only_upcoming_episodes_are_returned() {
    let owner = server();
    let server = &owner;
    media_mock(server, "anilist_media_kusuriya3.json", 200);
    schedule_mock(server, 1, "anilist_schedule_kusuriya3.json");
    let rig = rig(server);
    let show = rig
        .client
        .find_by_mal_id(61987, None, &deadline(&rig, 240))
        .unwrap()
        .unwrap();
    assert_eq!(show.episodes, vec![(12, 1_797_602_400)]);
}

#[test]
fn a_lookup_by_anilist_id_sends_the_id_not_the_mal_id() {
    let owner = server();
    let server = &owner;
    let by_id = server.mock(|when, then| {
        when.method(POST)
            .path("/")
            .body_includes("nextAiringEpisode")
            .body_includes("\"id\":205909");
        then.status(200).body(fixture("anilist_media_by_id.json"));
    });
    schedule_mock(server, 1, "anilist_schedule_none.json");
    let rig = rig(server);
    let show = rig
        .client
        .find_by_anilist_id(205909, Some(1), &deadline(&rig, 240))
        .unwrap()
        .unwrap();
    by_id.assert_calls(1);
    assert_eq!(show.anilist_id, 205909);
    assert_eq!(show.mal_id, Some(63293));
    assert!(show.episodes.is_empty());
}

#[test]
fn a_finished_show_returns_all_its_past_episodes_and_no_next_one() {
    let owner = server();
    let server = &owner;
    media_mock(server, "anilist_media_finished.json", 200);
    schedule_mock(server, 1, "anilist_schedule_finished.json");
    let rig = rig(server);
    let show = rig
        .client
        .find_by_mal_id(54492, Some(1), &deadline(&rig, 240))
        .unwrap()
        .unwrap();
    assert_eq!(show.status, MediaStatus::Finished);
    assert_eq!(show.next_airing, None);
    assert_eq!(show.total_episodes, Some(24));
    assert_eq!(show.episodes.first().map(|e| e.0), Some(1));
    assert_eq!(show.episodes.last().map(|e| e.0), Some(24));
    assert_eq!(show.episodes.len(), 24);
}

#[test]
fn a_show_without_a_schedule_costs_one_request_when_only_upcoming_is_wanted() {
    let owner = server();
    let server = &owner;
    media_mock(server, "anilist_media_no_schedule.json", 200);
    let schedule = schedule_mock(server, 1, "anilist_schedule_none.json");
    let rig = rig(server);

    let show = rig
        .client
        .find_by_anilist_id(198966, None, &deadline(&rig, 240))
        .unwrap()
        .unwrap();
    assert_eq!(show.status, MediaStatus::NotYetReleased);
    assert!(show.episodes.is_empty() && show.next_airing.is_none());
    assert_eq!(show.total_episodes, None);
    schedule.assert_calls(0);

    let show = rig
        .client
        .find_by_anilist_id(198966, Some(1), &deadline(&rig, 240))
        .unwrap()
        .unwrap();
    assert!(show.episodes.is_empty());
    schedule.assert_calls(1);
}

#[test]
fn an_unknown_show_is_none_not_an_error() {
    let owner = server();
    let server = &owner;
    media_mock(server, "anilist_media_not_found_404.json", 404);
    let rig = rig(server);
    let result = rig
        .client
        .find_by_mal_id(999_999_999, Some(1), &deadline(&rig, 240))
        .unwrap();
    assert!(result.is_none());
}

#[test]
fn a_long_schedule_is_read_newest_first_across_pages_and_stops_at_the_minimum() {
    let owner = server();
    let server = &owner;
    media_mock(server, "anilist_media_onepiece.json", 200);
    let page1 = schedule_mock(server, 1, "anilist_schedule_onepiece_p1.json");
    let page2 = schedule_mock(server, 2, "anilist_schedule_onepiece_p2.json");
    let rig = rig(server);

    let show = rig
        .client
        .find_by_mal_id(21, Some(1125), &deadline(&rig, 240))
        .unwrap()
        .unwrap();
    page1.assert_calls(1);
    page2.assert_calls(1);
    assert_eq!(
        show.total_episodes, None,
        "a long-running show has no count"
    );
    assert_eq!(show.episodes.first().map(|e| e.0), Some(1125));
    assert_eq!(show.episodes.last().map(|e| e.0), Some(1189));
    assert_eq!(show.episodes.len(), 1189 - 1125 + 1);
    assert!(
        show.episodes
            .windows(2)
            .all(|w| w[0].0 < w[1].0 && w[0].1 < w[1].1)
    );
}

#[test]
fn a_page_that_ends_far_below_the_minimum_needs_no_extra_page() {
    let owner = server();
    let server = &owner;
    media_mock(server, "anilist_media_onepiece.json", 200);
    let page1 = schedule_mock(server, 1, "anilist_schedule_onepiece_p1.json");
    let page2 = schedule_mock(server, 2, "anilist_schedule_onepiece_p2.json");
    let rig = rig(server);

    let show = rig
        .client
        .find_by_mal_id(21, Some(1180), &deadline(&rig, 240))
        .unwrap()
        .unwrap();
    page1.assert_calls(1);
    page2.assert_calls(0);
    assert_eq!(show.episodes.first().map(|e| e.0), Some(1180));
}

#[test]
fn a_schedule_that_never_reaches_the_minimum_is_an_error_not_a_partial_result() {
    let owner = server();
    let server = &owner;
    media_mock(server, "anilist_media_onepiece.json", 200);
    let nodes: Vec<String> = (0..50)
        .map(|i| {
            format!(
                "{{\"episode\":{},\"airingAt\":{}}}",
                5000 - i,
                1_000_000 - i
            )
        })
        .collect();
    let body = format!(
        "{{\"data\":{{\"Page\":{{\"pageInfo\":{{\"currentPage\":1,\"lastPage\":100,\"hasNextPage\":true}},\"airingSchedules\":[{}]}}}}}}",
        nodes.join(",")
    );
    let pages = server.mock(|when, then| {
        when.method(POST).path("/").body_includes("airingSchedules");
        then.status(200).body(body);
    });
    let rig = rig(server);
    let err = rig
        .client
        .find_by_mal_id(21, Some(1), &deadline(&rig, 10_000))
        .unwrap_err();
    assert!(matches!(err, Error::Api(_)), "{err:?}");
    pages.assert_calls(MAX_SCHEDULE_PAGES as usize);
}

#[test]
fn a_429_with_a_retry_after_that_fits_is_slept_and_retried_once() {
    let server = leaked_server();
    let mut limited = server.mock(|when, then| {
        when.method(POST)
            .path("/")
            .body_includes("nextAiringEpisode");
        then.status(429)
            .header("Retry-After", "5")
            .header("X-RateLimit-Limit", "30")
            .body(fixture("anilist_error_429_synthetic.json"));
    });
    let clock = Arc::new(FakeClock::new(1_800_000_000));
    let hook: Box<dyn FnOnce() + Send> = Box::new(move || {
        limited.delete();
        server.mock(|when, then| {
            when.method(POST)
                .path("/")
                .body_includes("nextAiringEpisode");
            then.status(200)
                .body(fixture("anilist_media_no_schedule.json"));
        });
    });
    let sleeper = Arc::new(HookSleeper {
        inner: FakeSleeper::new(clock.clone()),
        hook: Mutex::new(Some(hook)),
    });
    let client = AniListClient::new(&server.url("/"), "t", clock.clone(), sleeper.clone());
    let d = Deadline::new(clock.clone(), Duration::from_secs(240));

    let show = client.find_by_anilist_id(198966, None, &d).unwrap();
    assert!(show.is_some());
    assert_eq!(sleeper.inner.slept(), vec![Duration::from_secs(5)]);
}

#[test]
fn a_429_whose_retry_after_does_not_fit_is_returned_without_sleeping() {
    let owner = server();
    let server = &owner;
    let limited = server.mock(|when, then| {
        when.method(POST).path("/");
        then.status(429)
            .header("Retry-After", "300")
            .body(fixture("anilist_error_429_synthetic.json"));
    });
    let rig = rig(server);
    let err = rig
        .client
        .find_by_mal_id(1, Some(1), &deadline(&rig, 240))
        .unwrap_err();
    assert_eq!(err.retry_after(), Some(Duration::from_secs(300)), "{err:?}");
    assert!(rig.sleeper.slept().is_empty());
    limited.assert_calls(1);
}

#[test]
fn a_second_429_is_returned_and_a_missing_retry_after_defaults_to_a_minute() {
    let owner = server();
    let server = &owner;
    let limited = server.mock(|when, then| {
        when.method(POST).path("/");
        then.status(429)
            .body(fixture("anilist_error_429_synthetic.json"));
    });
    let rig = rig(server);
    let err = rig
        .client
        .find_by_mal_id(1, Some(1), &deadline(&rig, 240))
        .unwrap_err();
    assert_eq!(err.retry_after(), Some(Duration::from_secs(60)), "{err:?}");
    assert_eq!(rig.sleeper.slept(), vec![Duration::from_secs(60)]);
    limited.assert_calls(2);
}

#[test]
fn a_server_error_is_retryable_but_not_unreachable() {
    let owner = server();
    let server = &owner;
    server.mock(|when, then| {
        when.method(POST).path("/");
        then.status(503).body("maintenance");
    });
    let rig = rig(server);
    let err = rig
        .client
        .find_by_mal_id(1, Some(1), &deadline(&rig, 240))
        .unwrap_err();
    assert!(err.is_retryable() && !err.is_unreachable(), "{err:?}");
    assert!(err.to_string().contains("503"));
}

#[test]
fn malformed_json_and_graphql_errors_are_api_errors() {
    let owner = server();
    let server = &owner;
    let mut junk = server.mock(|when, then| {
        when.method(POST)
            .path("/")
            .body_includes("nextAiringEpisode");
        then.status(200).body("<html>not json</html>");
    });
    let rig = rig(server);
    let err = rig
        .client
        .find_by_mal_id(1, Some(1), &deadline(&rig, 240))
        .unwrap_err();
    assert!(
        matches!(&err, Error::Api(m) if m.contains("malformed")),
        "{err:?}"
    );
    junk.delete();

    server.mock(|when, then| {
        when.method(POST)
            .path("/")
            .body_includes("nextAiringEpisode");
        then.status(400)
            .body(fixture("anilist_error_bad_query_400.json"));
    });
    let err = rig
        .client
        .find_by_mal_id(1, Some(1), &deadline(&rig, 240))
        .unwrap_err();
    assert!(
        matches!(&err, Error::Api(m) if m.contains("Cannot query field")),
        "{err:?}"
    );
    assert!(!err.is_retryable());
}

#[test]
fn a_reply_that_has_the_wrong_shape_is_an_api_error() {
    let owner = server();
    let server = &owner;
    server.mock(|when, then| {
        when.method(POST).path("/");
        then.status(200)
            .body("{\"data\":{\"Media\":{\"id\":\"not a number\"}}}");
    });
    let rig = rig(server);
    let err = rig
        .client
        .find_by_mal_id(1, Some(1), &deadline(&rig, 240))
        .unwrap_err();
    assert!(
        matches!(&err, Error::Api(m) if m.contains("unexpected")),
        "{err:?}"
    );
}

#[test]
fn requests_are_paced_to_thirty_a_minute_by_default() {
    let owner = server();
    let server = &owner;
    media_mock(server, "anilist_media_no_schedule.json", 200);
    let rig = rig(server);
    let d = deadline(&rig, 600);
    for _ in 0..3 {
        rig.client.find_by_anilist_id(198966, None, &d).unwrap();
    }
    assert_eq!(
        rig.sleeper.slept(),
        vec![Duration::from_millis(2_000), Duration::from_millis(2_000)]
    );
}

#[test]
fn the_advertised_limit_can_slow_the_pace_but_never_speed_it_up() {
    let owner = server();
    let server = &owner;
    let mut slow = server.mock(|when, then| {
        when.method(POST).path("/");
        then.status(200)
            .header("X-RateLimit-Limit", "15")
            .body(fixture("anilist_media_no_schedule.json"));
    });
    let rig = rig(server);
    let d = deadline(&rig, 600);
    rig.client.find_by_anilist_id(1, None, &d).unwrap();
    rig.client.find_by_anilist_id(1, None, &d).unwrap();
    assert_eq!(rig.sleeper.slept(), vec![Duration::from_millis(4_000)]);
    slow.delete();

    server.mock(|when, then| {
        when.method(POST).path("/");
        then.status(200)
            .header("X-RateLimit-Limit", "90")
            .body(fixture("anilist_media_no_schedule.json"));
    });
    let rig2 = self::rig(server);
    let d2 = deadline(&rig2, 600);
    rig2.client.find_by_anilist_id(1, None, &d2).unwrap();
    rig2.client.find_by_anilist_id(1, None, &d2).unwrap();
    assert_eq!(rig2.sleeper.slept(), vec![Duration::from_millis(2_000)]);
}

#[test]
fn a_pacing_wait_that_does_not_fit_in_the_deadline_interrupts_without_a_request() {
    let owner = server();
    let server = &owner;
    let media = media_mock(server, "anilist_media_no_schedule.json", 200);
    let rig = rig(server);
    let d = deadline(&rig, 1);
    rig.client.find_by_anilist_id(1, None, &d).unwrap();
    let err = rig.client.find_by_anilist_id(1, None, &d).unwrap_err();
    assert!(matches!(err, Error::Interrupted), "{err:?}");
    media.assert_calls(1);
    assert!(rig.sleeper.slept().is_empty());
}

#[test]
fn an_expired_deadline_sends_nothing() {
    let owner = server();
    let server = &owner;
    let media = media_mock(server, "anilist_media_no_schedule.json", 200);
    let rig = rig(server);
    let d = deadline(&rig, 5);
    rig.clock.advance(10);
    let err = rig.client.find_by_mal_id(1, Some(1), &d).unwrap_err();
    assert!(matches!(err, Error::Interrupted), "{err:?}");
    media.assert_calls(0);
}

#[test]
fn a_title_search_returns_the_hits_in_order() {
    let owner = server();
    let server = &owner;
    let search = server.mock(|when, then| {
        when.method(POST)
            .path("/")
            .body_includes("SEARCH_MATCH")
            .body_includes("Kusuriya no Hitorigoto");
        then.status(200).body(fixture("anilist_search.json"));
    });
    let rig = rig(server);
    let hits = rig
        .client
        .search_title("  Kusuriya no Hitorigoto ", &deadline(&rig, 240))
        .unwrap();
    search.assert_calls(1);
    assert_eq!(hits.len(), 5);
    assert_eq!(hits[0].anilist_id, 161645);
    assert_eq!(hits[0].mal_id, Some(54492));
    assert_eq!(
        hits[0].title_romaji.as_deref(),
        Some("Kusuriya no Hitorigoto")
    );
    assert_eq!(hits[0].status, MediaStatus::Finished);
    assert_eq!(hits[2].status, MediaStatus::Releasing);
    assert_eq!(hits[4].format.as_deref(), Some("MOVIE"));
}

#[test]
fn an_empty_search_sends_nothing() {
    let owner = server();
    let server = &owner;
    let any = server.mock(|when, then| {
        when.method(POST).path("/");
        then.status(200).body("{}");
    });
    let rig = rig(server);
    assert!(
        rig.client
            .search_title("   ", &deadline(&rig, 240))
            .unwrap()
            .is_empty()
    );
    any.assert_calls(0);
}

#[test]
fn the_user_agent_is_sent() {
    let owner = server();
    let server = &owner;
    let mock = server.mock(|when, then| {
        when.method(POST)
            .path("/")
            .header("user-agent", "nyaawatch-test/1.0");
        then.status(200)
            .body(fixture("anilist_media_no_schedule.json"));
    });
    let rig = rig(server);
    rig.client
        .find_by_anilist_id(1, None, &deadline(&rig, 240))
        .unwrap();
    mock.assert_calls(1);
}

fn page_json(nodes: &[(i32, i64)], has_next: bool) -> String {
    let nodes: Vec<String> = nodes
        .iter()
        .map(|(episode, at)| format!("{{\"episode\":{episode},\"airingAt\":{at}}}"))
        .collect();
    format!(
        "{{\"data\":{{\"Page\":{{\"pageInfo\":{{\"currentPage\":1,\"lastPage\":3,\"hasNextPage\":{has_next}}},\"airingSchedules\":[{}]}}}}}}",
        nodes.join(",")
    )
}

fn page_mock<'a>(server: &'a MockServer, page: u32, body: String) -> Mock<'a> {
    let marker = format!("\"page\":{page}");
    server.mock(|when, then| {
        when.method(POST)
            .path("/")
            .body_includes("airingSchedules")
            .body_includes(&marker);
        then.status(200).body(body);
    })
}

#[test]
fn a_premiere_tie_that_straddles_a_page_boundary_is_not_cut_in_half() {
    let owner = server();
    let server = &owner;
    media_mock(server, "anilist_media_finished.json", 200);
    // Episodes 1, 2 and 3 air together; the page boundary falls between 1 and 2.
    let mut first: Vec<(i32, i64)> = (4..=52).rev().map(|e| (e, 2_000 + i64::from(e))).collect();
    first.push((1, 1_000));
    let page1 = page_mock(server, 1, page_json(&first, true));
    let page2 = page_mock(server, 2, page_json(&[(2, 1_000), (3, 1_000)], false));
    let page3 = page_mock(server, 3, page_json(&[], false));
    let rig = rig(server);

    let show = rig
        .client
        .find_by_mal_id(54492, Some(2), &deadline(&rig, 240))
        .unwrap()
        .unwrap();
    page1.assert_calls(1);
    page2.assert_calls(1);
    page3.assert_calls(0);
    assert_eq!(show.episodes.first(), Some(&(2, 1_000)));
    assert_eq!(show.episodes.len(), 51, "episodes 2 to 52");
}

#[test]
fn an_extra_page_is_read_only_when_a_page_ends_below_the_minimum() {
    let owner = server();
    let server = &owner;
    media_mock(server, "anilist_media_finished.json", 200);
    let mut nodes: Vec<(i32, i64)> = (3..=52).rev().map(|e| (e, 2_000 + i64::from(e))).collect();
    nodes.truncate(50);
    nodes.insert(10, (1, 1_000));
    nodes.truncate(50);
    let page1 = page_mock(server, 1, page_json(&nodes, true));
    let page2 = page_mock(server, 2, page_json(&[(2, 900)], false));
    let rig = rig(server);

    rig.client
        .find_by_mal_id(54492, Some(2), &deadline(&rig, 240))
        .unwrap();
    page1.assert_calls(1);
    page2.assert_calls(0);
}
