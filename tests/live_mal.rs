//! Talks to the real MyAnimeList API with the owner's own configuration, so it is ignored by default.
//! Run it by hand: `cargo test --test live_mal -- --ignored`.
//! It reads the user name from config.toml and the Client ID from the configured environment variable.

use std::sync::Arc;
use std::time::Duration;

use nyaawatch::clock::{Clock, SystemClock};
use nyaawatch::config::Config;
use nyaawatch::deadline::Deadline;
use nyaawatch::paths::{Paths, process_env};
use nyaawatch::providers::ListProvider;
use nyaawatch::providers::mal_api::MalClient;

#[test]
#[ignore = "uses the network and the owner's configuration"]
fn the_client_reads_the_configured_list_and_a_broadcast() {
    let paths = Paths::resolve(&process_env).unwrap();
    let config = Config::load(&paths.config_file()).unwrap();
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let client = MalClient::from_config(
        &config.mal,
        &process_env,
        &config.general.user_agent,
        clock.clone(),
    )
    .expect("the Client ID must be set in the environment");
    let deadline = Deadline::new(clock, Duration::from_secs(120));

    let entries = client
        .fetch_list(&config.mal.username, &config.mal.statuses, &deadline)
        .unwrap();
    println!("entries read: {}", entries.len());
    assert!(entries.iter().all(|e| e.mal_id > 0 && !e.title.is_empty()));

    let broadcast = client.anime_broadcast(61987, &deadline).unwrap();
    assert_eq!(broadcast.map(|b| b.weekday), Some(5), "Friday");
}
