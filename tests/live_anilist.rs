//! Talks to the real AniList API, so it is ignored by default.
//! Run it by hand: `cargo test --test live_anilist -- --ignored`.

use std::sync::Arc;
use std::time::Duration;

use nyaawatch::clock::{Clock, SystemClock};
use nyaawatch::deadline::Deadline;
use nyaawatch::providers::anilist::AniListClient;
use nyaawatch::providers::{MediaStatus, ScheduleProvider};

#[test]
#[ignore = "uses the network"]
fn the_client_reads_a_real_schedule_and_search() {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let client =
        AniListClient::production("nyaawatch/0.1 (personal use; live test)", clock.clone());
    let deadline = Deadline::new(clock, Duration::from_secs(120));

    let show = client
        .find_by_mal_id(54492, Some(1), &deadline)
        .unwrap()
        .expect("a known show");
    assert_eq!(show.anilist_id, 161645);
    assert_eq!(show.status, MediaStatus::Finished);
    assert_eq!(show.episodes.len(), 24);

    let none = client
        .find_by_mal_id(999_999_999, Some(1), &deadline)
        .unwrap();
    assert!(none.is_none());

    let hits = client
        .search_title("Kusuriya no Hitorigoto", &deadline)
        .unwrap();
    assert!(hits.iter().any(|h| h.anilist_id == 161645));
}
