use std::sync::Arc;
use std::time::Duration;

use httpmock::Method::GET;
use httpmock::{Mock, MockServer};

use super::*;
use crate::clock::FakeClock;
use crate::config::Mal;
use crate::providers::ratelimit::FakeSleeper;

const ID: &str = "test-client-id-123";

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

fn server() -> MockServer {
    MockServer::start()
}

struct Rig {
    client: MalClient,
    clock: Arc<FakeClock>,
    sleeper: Arc<FakeSleeper>,
}

fn rig(server: &MockServer) -> Rig {
    let clock = Arc::new(FakeClock::new(1_800_000_000));
    let sleeper = Arc::new(FakeSleeper::new(clock.clone()));
    let client = MalClient::new(
        &server.url("/v2"),
        ID,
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

fn list_mock<'a>(server: &'a MockServer, status: Option<&str>, name: &str) -> Mock<'a> {
    let body = fixture(name);
    let status = status.map(str::to_string);
    server.mock(|when, then| {
        let mut when = when
            .method(GET)
            .path("/v2/users/tester/animelist")
            .header("x-mal-client-id", ID)
            .header("user-agent", "nyaawatch-test/1.0");
        if let Some(status) = &status {
            when = when.query_param("status", status);
        }
        let _ = when;
        then.status(200)
            .header("Content-Type", "application/json")
            .body(body);
    })
}

fn error_mock<'a>(server: &'a MockServer, status: u16, name: &str) -> Mock<'a> {
    let body = fixture(name);
    server.mock(|when, then| {
        when.method(GET).path("/v2/users/tester/animelist");
        then.status(status)
            .header("Content-Type", "application/json")
            .body(body);
    })
}

fn fetch(rig: &Rig, statuses: &[&str]) -> Result<Vec<ListEntry>> {
    let statuses: Vec<String> = statuses.iter().map(|s| s.to_string()).collect();
    rig.client
        .fetch_list("tester", &statuses, &deadline(rig, 600))
}

#[test]
fn the_whole_list_is_read_across_pages_through_the_next_link() {
    let owner = server();
    let server = &owner;
    let first = server.mock(|when, then| {
        when.method(GET)
            .path("/v2/users/tester/animelist")
            .query_param("limit", "100")
            .query_param("nsfw", "true")
            .query_param(
                "fields",
                "list_status,num_episodes,status,alternative_titles",
            )
            .header("x-mal-client-id", ID);
        then.status(200).body(fixture("mal_animelist_page1.json"));
    });
    let second = server.mock(|when, then| {
        when.method(GET)
            .path("/v2/users/tester/animelist")
            .query_param("offset", "2")
            .header("x-mal-client-id", ID);
        then.status(200).body(fixture("mal_animelist_page2.json"));
    });
    let rig = rig(server);

    let entries = fetch(&rig, &[]).unwrap();

    first.assert_calls(1);
    second.assert_calls(1);
    assert_eq!(entries.len(), 4);
    let ids: Vec<u32> = entries.iter().map(|e| e.mal_id).collect();
    assert_eq!(ids, vec![21, 61987, 63293, 199]);

    let one_piece = &entries[0];
    assert_eq!(one_piece.title, "One Piece");
    assert_eq!(one_piece.list_status, ListStatus::Watching);
    assert_eq!(one_piece.watched, 3);
    assert_eq!(
        one_piece.total, None,
        "MAL reports 0 when the count is unknown"
    );
    assert_eq!(one_piece.airing_status, MediaStatus::Releasing);
    assert_eq!(one_piece.title_english.as_deref(), Some("One Piece"));

    let kusuriya = &entries[1];
    assert_eq!(kusuriya.list_status, ListStatus::PlanToWatch);
    assert_eq!(kusuriya.total, Some(12));
    assert_eq!(kusuriya.watched, 0);
    assert!(kusuriya.synonyms.iter().any(|s| s.contains("Pharmacist")));

    assert_eq!(entries[3].airing_status, MediaStatus::Finished);
}

#[test]
fn each_wanted_status_is_read_on_its_own() {
    let owner = server();
    let server = &owner;
    let watching = list_mock(server, Some("watching"), "mal_animelist_empty.json");
    let planned = list_mock(server, Some("plan_to_watch"), "mal_animelist_page2.json");
    let rig = rig(server);

    let entries = fetch(&rig, &["watching", "plan_to_watch"]).unwrap();

    watching.assert_calls(1);
    planned.assert_calls(1);
    assert_eq!(entries.len(), 2);
    assert!(
        entries
            .iter()
            .all(|e| e.list_status == ListStatus::PlanToWatch)
    );
}

#[test]
fn an_empty_list_is_an_empty_result() {
    let owner = server();
    let server = &owner;
    list_mock(server, None, "mal_animelist_empty.json");
    let rig = rig(server);
    assert!(fetch(&rig, &[]).unwrap().is_empty());
}

#[test]
fn the_next_link_never_leads_the_client_id_to_another_host() {
    let owner = server();
    let server = &owner;
    // The fixture's next link points at api.myanimelist.net; the request must stay on the mock server.
    let second = server.mock(|when, then| {
        when.method(GET)
            .path("/v2/users/tester/animelist")
            .query_param("offset", "2");
        then.status(200).body(fixture("mal_animelist_page2.json"));
    });
    server.mock(|when, then| {
        when.method(GET)
            .path("/v2/users/tester/animelist")
            .query_param("limit", "100");
        then.status(200).body(fixture("mal_animelist_page1.json"));
    });
    let rig = rig(server);
    assert_eq!(fetch(&rig, &[]).unwrap().len(), 4);
    second.assert_calls(1);
}

#[test]
fn a_next_link_without_a_query_is_an_error() {
    let owner = server();
    let server = &owner;
    server.mock(|when, then| {
        when.method(GET).path("/v2/users/tester/animelist");
        then.status(200).body(
            "{\"data\":[],\"paging\":{\"next\":\"https://api.myanimelist.net/v2/users/tester/animelist\"}}",
        );
    });
    let rig = rig(server);
    let err = fetch(&rig, &[]).unwrap_err();
    assert!(
        matches!(&err, Error::Api(m) if m.contains("next-page link")),
        "{err:?}"
    );
}

#[test]
fn a_list_that_never_ends_is_cut_off() {
    let owner = server();
    let server = &owner;
    let endless = server.mock(|when, then| {
        when.method(GET).path("/v2/users/tester/animelist");
        then.status(200).body(
            "{\"data\":[],\"paging\":{\"next\":\"https://api.myanimelist.net/v2/users/tester/animelist?offset=1\"}}",
        );
    });
    let rig = rig(server);
    let err = fetch(&rig, &[]).unwrap_err();
    assert!(
        matches!(&err, Error::Api(m) if m.contains("more than")),
        "{err:?}"
    );
    endless.assert_calls(MAX_PAGES as usize);
}

#[test]
fn malformed_and_misshapen_answers_are_api_errors() {
    let owner = server();
    let server = &owner;
    let mut junk = server.mock(|when, then| {
        when.method(GET).path("/v2/users/tester/animelist");
        then.status(200).body("<html>maintenance</html>");
    });
    let rig = rig(server);
    let err = fetch(&rig, &[]).unwrap_err();
    assert!(
        matches!(&err, Error::Api(m) if m.contains("unexpected")),
        "{err:?}"
    );
    junk.delete();

    server.mock(|when, then| {
        when.method(GET).path("/v2/users/tester/animelist");
        then.status(200)
            .body("{\"data\":[{\"node\":{\"id\":\"x\"}}]}");
    });
    let err = fetch(&rig, &[]).unwrap_err();
    assert!(
        matches!(&err, Error::Api(m) if m.contains("unexpected")),
        "{err:?}"
    );
}

#[test]
fn every_failure_has_a_message_the_owner_can_act_on() {
    let cases: [(u16, &str, &str); 4] = [
        (
            400,
            "mal_error_bad_client_id_400.json",
            "rejected the Client ID",
        ),
        (401, "mal_error_invalid_token_401.json", "wants a login"),
        (403, "mal_error_forbidden_403.json", "private"),
        (400, "mal_error_bad_status_400.json", "rejected the request"),
    ];
    for (status, file, expected) in cases {
        let owner = server();
        let server = &owner;
        error_mock(server, status, file);
        let rig = rig(server);
        let err = fetch(&rig, &[]).unwrap_err();
        assert!(
            matches!(&err, Error::Api(m) if m.contains(expected)),
            "{status}: {err:?}"
        );
        assert!(
            !err.to_string().contains(ID),
            "the Client ID must not appear in {err}"
        );
        assert!(!err.is_retryable());
    }
}

#[test]
fn an_unknown_user_is_not_found() {
    let owner = server();
    let server = &owner;
    error_mock(server, 404, "mal_error_not_found_404.json");
    let rig = rig(server);
    let err = fetch(&rig, &[]).unwrap_err();
    assert!(
        matches!(&err, Error::NotFound(m) if m.contains("tester")),
        "{err:?}"
    );
}

#[test]
fn a_server_error_is_retryable_and_a_429_carries_its_retry_time() {
    let owner = server();
    let server = &owner;
    let mut broken = server.mock(|when, then| {
        when.method(GET).path("/v2/users/tester/animelist");
        then.status(503).body("");
    });
    let rig = rig(server);
    let err = fetch(&rig, &[]).unwrap_err();
    assert!(err.is_retryable() && !err.is_unreachable(), "{err:?}");
    broken.delete();

    let limited = server.mock(|when, then| {
        when.method(GET).path("/v2/users/tester/animelist");
        then.status(429).header("Retry-After", "300").body("");
    });
    let err = rig
        .client
        .fetch_list("tester", &[], &deadline(&rig, 100))
        .unwrap_err();
    assert_eq!(err.retry_after(), Some(Duration::from_secs(300)), "{err:?}");
    limited.assert_calls(1);
    assert!(
        rig.sleeper
            .slept()
            .iter()
            .all(|d| *d < Duration::from_secs(300)),
        "300 s does not fit in 100 s, so it is not slept (only the 1.1 s pacing is)"
    );
}

#[test]
fn a_short_429_is_slept_once_and_then_given_up_on() {
    let owner = server();
    let server = &owner;
    let limited = server.mock(|when, then| {
        when.method(GET).path("/v2/users/tester/animelist");
        then.status(429).header("Retry-After", "10").body("");
    });
    let rig = rig(server);
    let err = fetch(&rig, &[]).unwrap_err();
    assert_eq!(err.retry_after(), Some(Duration::from_secs(10)));
    limited.assert_calls(2);
    assert_eq!(rig.sleeper.slept(), vec![Duration::from_secs(10)]);
}

#[test]
fn bad_user_names_are_refused_before_any_request() {
    let owner = server();
    let server = &owner;
    let any = server.mock(|when, then| {
        when.method(GET);
        then.status(200).body("{\"data\":[]}");
    });
    let rig = rig(server);
    for name in ["@me", "", "bad/name", "a b", "x?y=1", "..", "name%2Fx"] {
        let err = rig
            .client
            .fetch_list(name, &[], &deadline(&rig, 60))
            .unwrap_err();
        assert!(matches!(err, Error::Api(_)), "{name}: {err:?}");
    }
    any.assert_calls(0);
    let ok = list_mock(server, None, "mal_animelist_empty.json");
    let _ = ok;
    assert!(check_username("Dead_Eyes-7").is_ok());
}

#[test]
fn the_client_id_comes_from_the_config_and_is_never_shown() {
    let clock: Arc<dyn Clock> = Arc::new(FakeClock::new(0));
    let config = Mal::default();

    let none = |_: &str| None;
    let err = MalClient::from_config(&config, &none, "ua", clock.clone()).unwrap_err();
    assert!(
        matches!(&err, Error::Api(m) if m.contains("NYAAWATCH_MAL_CLIENT_ID")),
        "{err:?}"
    );

    let with_env = |name: &str| (name == "NYAAWATCH_MAL_CLIENT_ID").then(|| ID.to_string());
    let client = MalClient::from_config(&config, &with_env, "ua", clock.clone()).unwrap();
    assert_eq!(client.client_id, ID);
    assert!(!format!("{client:?}").contains(ID));

    let file_config = Mal {
        client_id: "from-file".into(),
        client_id_env: None,
        ..Mal::default()
    };
    let client = MalClient::from_config(&file_config, &none, "ua", clock.clone()).unwrap();
    assert_eq!(client.client_id, "from-file");

    let nothing = Mal {
        client_id_env: None,
        ..Mal::default()
    };
    let err = MalClient::from_config(&nothing, &none, "ua", clock).unwrap_err();
    assert!(
        matches!(&err, Error::Api(m) if m.contains("client_id")),
        "{err:?}"
    );
}

#[test]
fn requests_are_at_least_1_1_seconds_apart() {
    let owner = server();
    let server = &owner;
    list_mock(server, None, "mal_animelist_empty.json");
    let rig = rig(server);
    for _ in 0..3 {
        fetch(&rig, &[]).unwrap();
    }
    assert_eq!(
        rig.sleeper.slept(),
        vec![Duration::from_millis(1_100), Duration::from_millis(1_100)]
    );
}

#[test]
fn no_minute_ever_holds_more_than_sixty_requests() {
    let owner = server();
    let server = &owner;
    server.mock(|when, then| {
        when.method(GET).path_includes("/v2/anime/");
        then.status(200).body(fixture("mal_anime_broadcast.json"));
    });
    let rig = rig(server);
    let d = deadline(&rig, 100_000);
    let mut times = Vec::new();
    for _ in 0..130 {
        rig.client.anime_broadcast(61987, &d).unwrap();
        times.push(rig.clock.now_millis());
    }
    for pair in times.windows(2) {
        assert!(pair[1] - pair[0] >= 1_100, "{pair:?}");
    }
    let busiest = times
        .iter()
        .map(|&start| {
            times
                .iter()
                .filter(|&&t| t >= start && t < start + 60_000)
                .count()
        })
        .max()
        .unwrap();
    assert!(busiest <= 60, "{busiest} requests inside one minute");
}

#[test]
fn the_broadcast_is_read_as_a_weekday_and_a_japanese_time() {
    let owner = server();
    let server = &owner;
    server.mock(|when, then| {
        when.method(GET)
            .path("/v2/anime/61987")
            .query_param("fields", "broadcast")
            .header("x-mal-client-id", ID);
        then.status(200).body(fixture("mal_anime_broadcast.json"));
    });
    server.mock(|when, then| {
        when.method(GET).path("/v2/anime/199");
        then.status(200)
            .body(fixture("mal_anime_no_broadcast.json"));
    });
    server.mock(|when, then| {
        when.method(GET).path("/v2/anime/404404");
        then.status(404)
            .body(fixture("mal_error_not_found_404.json"));
    });
    server.mock(|when, then| {
        when.method(GET).path("/v2/anime/7");
        then.status(200).body(
            "{\"id\":7,\"broadcast\":{\"day_of_the_week\":\"other\",\"start_time\":\"01:00\"}}",
        );
    });
    server.mock(|when, then| {
        when.method(GET).path("/v2/anime/8");
        then.status(200)
            .body("{\"id\":8,\"broadcast\":{\"day_of_the_week\":\"sunday\"}}");
    });
    let rig = rig(server);
    let d = deadline(&rig, 600);

    assert_eq!(
        rig.client.anime_broadcast(61987, &d).unwrap(),
        Some(Broadcast {
            weekday: 5,
            time: "23:00".into()
        })
    );
    assert_eq!(
        rig.client.anime_broadcast(199, &d).unwrap(),
        None,
        "a film has none"
    );
    assert_eq!(rig.client.anime_broadcast(404404, &d).unwrap(), None);
    assert_eq!(
        rig.client.anime_broadcast(7, &d).unwrap(),
        None,
        "an unknown weekday"
    );
    assert_eq!(
        rig.client.anime_broadcast(8, &d).unwrap(),
        None,
        "no start time"
    );
}

#[test]
fn a_broadcast_lookup_with_a_rejected_client_id_is_an_error() {
    let owner = server();
    let server = &owner;
    server.mock(|when, then| {
        when.method(GET).path("/v2/anime/1");
        then.status(400)
            .body(fixture("mal_error_bad_client_id_400.json"));
    });
    let rig = rig(server);
    let err = rig
        .client
        .anime_broadcast(1, &deadline(&rig, 60))
        .unwrap_err();
    assert!(
        matches!(&err, Error::Api(m) if m.contains("Client ID")),
        "{err:?}"
    );
}

#[test]
fn an_expired_deadline_sends_nothing() {
    let owner = server();
    let server = &owner;
    let any = server.mock(|when, then| {
        when.method(GET);
        then.status(200).body("{\"data\":[]}");
    });
    let rig = rig(server);
    let d = deadline(&rig, 5);
    rig.clock.advance(10);
    let err = rig.client.fetch_list("tester", &[], &d).unwrap_err();
    assert!(matches!(err, Error::Interrupted), "{err:?}");
    any.assert_calls(0);
}

#[test]
fn entries_with_missing_optional_parts_still_map() {
    let item: ListItem = serde_json::from_str("{\"node\":{\"id\":5,\"title\":\"Bare\"}}").unwrap();
    let entry = entry_from(item);
    assert_eq!(entry.mal_id, 5);
    assert_eq!(entry.title, "Bare");
    assert_eq!(entry.title_english, None);
    assert!(entry.synonyms.is_empty());
    assert_eq!(entry.list_status, ListStatus::Other(String::new()));
    assert_eq!((entry.watched, entry.total), (0, None));

    let item: ListItem = serde_json::from_str(
        "{\"node\":{\"id\":6,\"title\":\"T\",\"num_episodes\":12,\"status\":\"not_yet_aired\",\"alternative_titles\":{\"en\":\"  \",\"synonyms\":[\"S\"]}},\"list_status\":{\"status\":\"on_hold\",\"num_episodes_watched\":4}}",
    )
    .unwrap();
    let entry = entry_from(item);
    assert_eq!(
        entry.title_english, None,
        "a blank English title counts as none"
    );
    assert_eq!(entry.synonyms, vec!["S".to_string()]);
    assert_eq!(entry.list_status, ListStatus::OnHold);
    assert_eq!((entry.watched, entry.total), (4, Some(12)));
    assert_eq!(entry.airing_status, MediaStatus::NotYetReleased);
}
