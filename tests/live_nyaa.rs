//! Talks to the real nyaa.si, so it is ignored by default.
//! Run it by hand: `cargo test --test live_nyaa -- --ignored`.

use std::sync::Arc;
use std::time::Duration;

use nyaawatch::clock::{Clock, SystemClock};
use nyaawatch::config::Config;
use nyaawatch::deadline::Deadline;
use nyaawatch::nyaa::ReleaseSource;
use nyaawatch::nyaa::client::NyaaClient;
use nyaawatch::nyaa::query::{SearchQuery, tag_terms};

fn query(titles: &[&str]) -> SearchQuery {
    SearchQuery {
        titles: titles.iter().map(|t| t.to_string()).collect(),
        resolution: "1080p".into(),
        ..SearchQuery::default()
    }
}

#[test]
#[ignore = "uses the network"]
fn built_queries_find_real_releases_and_parse() {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let client = NyaaClient::from_config(&Config::default(), clock.clone());
    let deadline = Deadline::new(clock, Duration::from_secs(120));

    // Two titles in one request, newest first.
    let found = client
        .search(
            &query(&["Tensei shitara Ken deshita", "Reincarnated as a Sword"]),
            &deadline,
        )
        .unwrap();
    println!("two titles: {} releases", found.len());
    assert!(!found.is_empty() && found.len() <= 75);
    assert!(
        found
            .windows(2)
            .all(|w| w[0].published_at >= w[1].published_at),
        "newest first"
    );

    // A required tag narrows the same show to releases that say so.
    let mut tagged = query(&["Tensei shitara Ken deshita", "Reincarnated as a Sword"]);
    tagged.tag_terms = tag_terms(true, false);
    let dual = client.search(&tagged, &deadline).unwrap();
    println!("dual audio: {} releases", dual.len());
    assert!(!dual.is_empty());
    assert!(
        dual.iter().all(|r| r.title.to_lowercase().contains("dual")),
        "every hit says dual"
    );

    // A title with an apostrophe is searched under both spellings.
    let apostrophe = client
        .search(
            &query(&["The Returner's Magic Should Be Special"]),
            &deadline,
        )
        .unwrap();
    println!("apostrophe: {} releases", apostrophe.len());
    assert!(apostrophe.iter().any(|r| r.title.contains("Returner's")));
    assert!(apostrophe.iter().any(|r| r.title.contains("Returners")));

    // No match is an empty list, not an error.
    let none = client
        .search(
            &query(&["Zzzz Qqqq Nonexistent Show Title 9f3k"]),
            &deadline,
        )
        .unwrap();
    assert!(none.is_empty());
}
