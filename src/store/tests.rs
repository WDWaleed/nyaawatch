use super::*;

const RETRY: i64 = 15 * 60;

fn store() -> Store {
    Store::open_in_memory().unwrap()
}

fn add_show(store: &Store, title: &str) -> i64 {
    store.insert_show(&Show::new(title)).unwrap()
}

fn sched(number: i32, airing_at: i64) -> ScheduledEpisode {
    ScheduledEpisode {
        number,
        airing_at,
        due_at: airing_at + 20 * 60,
        window_ends_at: airing_at + 20 * 60 + 12 * 3600,
    }
}

fn seed(store: &mut Store, show: i64, eps: &[ScheduledEpisode]) {
    store
        .upsert_scheduled(show, eps, UpsertOptions::default())
        .unwrap();
}

fn numbers(eps: &[Episode]) -> Vec<(i64, i32)> {
    eps.iter().map(|e| (e.show_id, e.number)).collect()
}

#[test]
fn a_new_database_is_migrated_and_reopening_is_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("data").join("state.db");
    {
        let s = Store::open(&path).unwrap();
        assert_eq!(s.schema_version().unwrap(), 1);
        add_show(&s, "Kept");
    }
    let s = Store::open(&path).unwrap();
    assert_eq!(s.schema_version().unwrap(), 1);
    assert_eq!(s.list_shows(false).unwrap().len(), 1);
    assert_eq!(store().schema_version().unwrap(), 1);
}

#[test]
fn a_file_database_uses_wal_and_enforces_foreign_keys() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(&dir.path().join("state.db")).unwrap();
    let mode: String = s
        .conn
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
    let fk: bool = s
        .conn
        .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
        .unwrap();
    assert!(fk);
    let timeout: i64 = s
        .conn
        .query_row("PRAGMA busy_timeout", [], |r| r.get(0))
        .unwrap();
    assert_eq!(timeout, 5000);
    let orphan = s.conn.execute(
        "INSERT INTO episodes (show_id, number, airing_at, due_at, window_ends_at) VALUES (99, 1, 0, 0, 0)",
        [],
    );
    assert!(orphan.is_err());
}

#[test]
fn a_database_from_a_newer_program_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.db");
    drop(Store::open(&path).unwrap());
    Connection::open(&path)
        .unwrap()
        .pragma_update(None, "user_version", 99)
        .unwrap();
    match Store::open(&path) {
        Err(StoreError::TooNew {
            found: 99,
            known: 1,
        }) => {}
        other => panic!("expected TooNew, got {:?}", other.err()),
    }
}

#[test]
fn a_show_round_trips_with_every_field() {
    let s = store();
    let mut show = Show::new("Sousou no Frieren");
    show.mal_id = Some(52991);
    show.anilist_id = Some(154587);
    show.enabled = false;
    show.search_query = Some("\"Frieren\" 1080p".into());
    show.groups = Some(vec!["Judas".into(), "ToonsHub".into()]);
    show.resolution = Some("720p".into());
    show.delay_minutes = Some(5);
    show.episode_offset = -12;
    show.require_dual_audio = Some(true);
    show.require_multi_subs = Some(false);
    show.aliases = vec!["Frieren".into(), "葬送のフリーレン".into()];
    show.schedule_refreshed_at = Some(1_700_000_000);
    show.schedule_attempted_at = Some(1_700_000_100);
    show.schedule_failures = 3;
    show.save_subdir = "Sousou no Frieren".into();
    show.manual = Some(ManualSchedule {
        weekday: 5,
        time: "23:00".into(),
        zone: "Asia/Tokyo".into(),
        next_episode: 4,
    });
    show.track_from = TrackFrom::Episode(9);
    show.first_episode = 9;
    show.query_title = Some("Frieren".into());

    let id = s.insert_show(&show).unwrap();
    show.id = id;
    assert_eq!(s.get_show(id).unwrap().unwrap(), show);

    show.title = "Renamed".into();
    show.groups = None;
    show.manual = None;
    show.archived = true;
    s.update_show(&show).unwrap();
    assert_eq!(s.get_show(id).unwrap().unwrap(), show);

    let defaults = Show::new("Plain");
    let id2 = s.insert_show(&defaults).unwrap();
    let back = s.get_show(id2).unwrap().unwrap();
    assert_eq!(back.id, id2);
    assert_eq!(Show { id: 0, ..back }, defaults);
}

#[test]
fn ids_are_never_reused_and_provider_ids_are_unique() {
    let s = store();
    let mut a = Show::new("A");
    a.mal_id = Some(1);
    a.anilist_id = Some(10);
    let first = s.insert_show(&a).unwrap();
    let mut dup = Show::new("A again");
    dup.mal_id = Some(1);
    assert!(s.insert_show(&dup).is_err());
    let mut dup = Show::new("A again");
    dup.anilist_id = Some(10);
    assert!(s.insert_show(&dup).is_err());
    let mut none1 = Show::new("No ids 1");
    none1.mal_id = None;
    s.insert_show(&none1).unwrap();
    s.insert_show(&Show::new("No ids 2")).unwrap();

    let mut store = s;
    assert_eq!(store.remove_show(first).unwrap(), Removal::Deleted);
    let next = store.insert_show(&Show::new("B")).unwrap();
    assert!(next > first + 2, "{next} should not reuse {first}");
    assert_eq!(store.find_show_by_mal_id(1).unwrap(), None);
}

#[test]
fn shows_are_found_by_provider_id_including_archived_ones() {
    let s = store();
    let mut a = Show::new("A");
    a.mal_id = Some(7);
    a.anilist_id = Some(70);
    a.archived = true;
    let id = s.insert_show(&a).unwrap();
    assert_eq!(s.find_show_by_mal_id(7).unwrap().unwrap().id, id);
    assert_eq!(s.find_show_by_anilist_id(70).unwrap().unwrap().id, id);
    assert!(s.list_shows(false).unwrap().is_empty());
    assert_eq!(s.list_shows(true).unwrap().len(), 1);
    s.restore_show(id).unwrap();
    let back = s.get_show(id).unwrap().unwrap();
    assert!(!back.archived && back.enabled);
    assert!(matches!(s.restore_show(999), Err(StoreError::NotFound(_))));
    assert!(matches!(
        s.set_enabled(999, true),
        Err(StoreError::NotFound(_))
    ));
}

#[test]
fn upsert_inserts_only_from_first_episode_on() {
    let mut s = store();
    let mut show = Show::new("A");
    show.first_episode = 5;
    let id = s.insert_show(&show).unwrap();
    let report = s
        .upsert_scheduled(
            id,
            &[sched(3, 1000), sched(5, 2000), sched(6, 3000)],
            UpsertOptions::default(),
        )
        .unwrap();
    assert_eq!(
        report,
        UpsertReport {
            inserted: 2,
            ..Default::default()
        }
    );
    let all = s.episodes_for_show(id).unwrap();
    assert_eq!(all.iter().map(|e| e.number).collect::<Vec<_>>(), vec![5, 6]);
    assert!(all.iter().all(|e| e.state == EpState::Pending));
    let report = s
        .upsert_scheduled(
            id,
            &[sched(5, 2000), sched(6, 3000)],
            UpsertOptions::default(),
        )
        .unwrap();
    assert_eq!(report, UpsertReport::default());
    assert!(matches!(
        s.upsert_scheduled(404, &[], UpsertOptions::default()),
        Err(StoreError::NotFound(_))
    ));
}

#[test]
fn a_moved_air_time_resets_the_attempts_of_a_pending_episode() {
    let mut s = store();
    let id = add_show(&s, "A");
    seed(&mut s, id, &[sched(1, 1000)]);
    let mut ep = s.get_episode(id, 1).unwrap().unwrap();
    ep.searches_completed = 2;
    ep.last_attempt_at = Some(5000);
    ep.last_error = Some("boom".into());
    ep.window_override_until = Some(99_999);
    s.save_episode(&ep).unwrap();

    let moved = sched(1, 1000 + 7 * 86_400);
    let report = s
        .upsert_scheduled(id, &[moved], UpsertOptions::default())
        .unwrap();
    assert_eq!(report.updated, 1);
    let ep = s.get_episode(id, 1).unwrap().unwrap();
    assert_eq!(ep.airing_at, moved.airing_at);
    assert_eq!(ep.due_at, moved.due_at);
    assert_eq!(ep.window_ends_at, moved.window_ends_at);
    assert_eq!(
        (ep.searches_completed, ep.last_attempt_at, ep.last_error),
        (0, None, None)
    );
    assert_eq!(
        ep.window_override_until,
        Some(99_999),
        "a retry window survives refreshes"
    );
}

#[test]
fn a_changed_delay_moves_the_times_but_keeps_the_attempts() {
    let mut s = store();
    let id = add_show(&s, "A");
    seed(&mut s, id, &[sched(1, 1000)]);
    let mut ep = s.get_episode(id, 1).unwrap().unwrap();
    ep.searches_completed = 1;
    ep.last_attempt_at = Some(4000);
    s.save_episode(&ep).unwrap();

    let shifted = ScheduledEpisode {
        due_at: 1000 + 5 * 60,
        window_ends_at: 1000 + 5 * 60 + 12 * 3600,
        ..sched(1, 1000)
    };
    let report = s
        .upsert_scheduled(id, &[shifted], UpsertOptions::default())
        .unwrap();
    assert_eq!(report.updated, 1);
    let ep = s.get_episode(id, 1).unwrap().unwrap();
    assert_eq!(
        (ep.due_at, ep.searches_completed, ep.last_attempt_at),
        (1300, 1, Some(4000))
    );
}

#[test]
fn a_stored_pick_and_finished_episodes_are_never_touched() {
    let mut s = store();
    let id = add_show(&s, "A");
    seed(
        &mut s,
        id,
        &[
            sched(1, 1000),
            sched(2, 2000),
            sched(3, 3000),
            sched(4, 4000),
            sched(5, 5000),
        ],
    );
    let mut picked = s.get_episode(id, 1).unwrap().unwrap();
    picked.info_hash = Some("abc".into());
    picked.release_title = Some("[G] A - 01".into());
    picked.pick_url = Some("https://example.invalid/1.torrent".into());
    picked.last_attempt_at = Some(1500);
    s.save_episode(&picked).unwrap();
    s.set_state(id, 2, EpState::Grabbed).unwrap();
    s.set_state(id, 3, EpState::HandedOff).unwrap();
    s.set_state(id, 4, EpState::Completed).unwrap();
    s.set_state(id, 5, EpState::Skipped).unwrap();
    let before = s.episodes_for_show(id).unwrap();

    let far = 100 * 86_400;
    let moved: Vec<_> = (1..=5).map(|n| sched(n, far + n as i64)).collect();
    let report = s
        .upsert_scheduled(
            id,
            &moved,
            UpsertOptions {
                prune_vanished: true,
            },
        )
        .unwrap();
    assert_eq!(report, UpsertReport::default());
    assert_eq!(s.episodes_for_show(id).unwrap(), before);
}

#[test]
fn a_missed_episode_returns_only_when_its_air_time_moved_past_the_old_window() {
    let mut s = store();
    let id = add_show(&s, "A");
    let original = sched(1, 1000);
    seed(&mut s, id, &[original, sched(2, 1000)]);
    for n in [1, 2] {
        let mut ep = s.get_episode(id, n).unwrap().unwrap();
        ep.state = EpState::Missed;
        ep.searches_completed = 3;
        ep.last_attempt_at = Some(original.window_ends_at);
        ep.last_error = Some("not found".into());
        s.save_episode(&ep).unwrap();
    }

    let within = sched(1, original.window_ends_at - 1);
    let beyond = sched(2, original.window_ends_at + 1);
    let report = s
        .upsert_scheduled(id, &[within, beyond], UpsertOptions::default())
        .unwrap();
    assert_eq!(report.revived, 1);
    assert_eq!(
        s.get_episode(id, 1).unwrap().unwrap().state,
        EpState::Missed
    );
    let revived = s.get_episode(id, 2).unwrap().unwrap();
    assert_eq!(revived.state, EpState::Pending);
    assert_eq!(revived.airing_at, beyond.airing_at);
    assert_eq!(revived.due_at, beyond.due_at);
    assert_eq!(
        (
            revived.searches_completed,
            revived.last_attempt_at,
            revived.last_error
        ),
        (0, None, None)
    );
}

#[test]
fn vanished_never_attempted_rows_are_deleted_only_when_asked() {
    let mut s = store();
    let id = add_show(&s, "A");
    seed(
        &mut s,
        id,
        &[
            sched(1, 1000),
            sched(2, 2000),
            sched(3, 3000),
            sched(4, 4000),
        ],
    );
    let mut attempted = s.get_episode(id, 2).unwrap().unwrap();
    attempted.last_attempt_at = Some(2500);
    s.save_episode(&attempted).unwrap();
    s.set_state(id, 3, EpState::Completed).unwrap();

    let keep_one = [sched(1, 1000)];
    let kept = s
        .upsert_scheduled(id, &keep_one, UpsertOptions::default())
        .unwrap();
    assert_eq!(kept.deleted, 0);
    assert_eq!(s.episodes_for_show(id).unwrap().len(), 4);

    let pruned = s
        .upsert_scheduled(
            id,
            &keep_one,
            UpsertOptions {
                prune_vanished: true,
            },
        )
        .unwrap();
    assert_eq!(pruned.deleted, 1);
    let left: Vec<i32> = s
        .episodes_for_show(id)
        .unwrap()
        .iter()
        .map(|e| e.number)
        .collect();
    assert_eq!(
        left,
        vec![1, 2, 3],
        "attempted and finished rows stay, episode 4 was never attempted"
    );
}

#[test]
fn pending_due_filters_by_show_state_due_time_and_retry_gap() {
    let mut s = store();
    let on = add_show(&s, "On");
    let off = add_show(&s, "Off");
    let gone = add_show(&s, "Archived");
    seed(&mut s, on, &[sched(1, 0), sched(2, 10_000_000)]);
    seed(&mut s, off, &[sched(1, 0)]);
    seed(&mut s, gone, &[sched(1, 0)]);
    s.set_enabled(off, false).unwrap();
    let mut archived = s.get_show(gone).unwrap().unwrap();
    archived.archived = true;
    s.update_show(&archived).unwrap();

    let now = 3 * 3600;
    assert_eq!(numbers(&s.pending_due(now, RETRY).unwrap()), vec![(on, 1)]);
    assert!(
        s.pending_due(sched(1, 0).due_at - 1, RETRY)
            .unwrap()
            .is_empty()
    );
    s.set_state(on, 1, EpState::Grabbed).unwrap();
    assert!(s.pending_due(now, RETRY).unwrap().is_empty());
}

#[test]
fn the_retry_gap_is_fourteen_minutes_by_default() {
    let mut s = store();
    let id = add_show(&s, "A");
    seed(&mut s, id, &[sched(1, 0)]);
    let mut ep = s.get_episode(id, 1).unwrap().unwrap();
    let last = ep.due_at + 100;
    ep.last_attempt_at = Some(last);
    s.save_episode(&ep).unwrap();

    let gap = |secs: i64| s.pending_due(last + secs, RETRY).unwrap().len();
    assert_eq!(
        gap(13 * 60 + 59),
        0,
        "13:59 after the last attempt is skipped"
    );
    assert_eq!(gap(14 * 60), 1, "14:00 is searched");
    assert_eq!(gap(15 * 60), 1, "15:00 is searched");
}

#[test]
fn an_attempted_episode_whose_due_time_moved_into_the_future_is_not_due() {
    let mut s = store();
    let id = add_show(&s, "A");
    seed(&mut s, id, &[sched(1, 0)]);
    let mut ep = s.get_episode(id, 1).unwrap().unwrap();
    ep.last_attempt_at = Some(ep.due_at + 10);
    ep.due_at += 7 * 86_400;
    ep.window_ends_at += 7 * 86_400;
    s.save_episode(&ep).unwrap();
    assert!(s.pending_due(ep.due_at - 1, RETRY).unwrap().is_empty());
    assert_eq!(s.pending_due(ep.due_at, RETRY).unwrap().len(), 1);
}

#[test]
fn new_and_retried_episodes_compete_by_waiting_time() {
    let mut s = store();
    let a = add_show(&s, "A");
    let b = add_show(&s, "B");
    let c = add_show(&s, "C");
    // A: never searched, due at 10_000. B: retried, eligible again at 8_000 + 840.
    // C: never searched, due at 9_000. Longest-waiting first: B (8_840), C (9_000), A (10_000).
    s.upsert_scheduled(
        a,
        &[ScheduledEpisode {
            number: 1,
            airing_at: 8800,
            due_at: 10_000,
            window_ends_at: 53_200,
        }],
        UpsertOptions::default(),
    )
    .unwrap();
    s.upsert_scheduled(
        b,
        &[ScheduledEpisode {
            number: 1,
            airing_at: 100,
            due_at: 1000,
            window_ends_at: 44_200,
        }],
        UpsertOptions::default(),
    )
    .unwrap();
    s.upsert_scheduled(
        c,
        &[ScheduledEpisode {
            number: 1,
            airing_at: 7800,
            due_at: 9000,
            window_ends_at: 52_200,
        }],
        UpsertOptions::default(),
    )
    .unwrap();
    let mut retried = s.get_episode(b, 1).unwrap().unwrap();
    retried.last_attempt_at = Some(8000);
    s.save_episode(&retried).unwrap();

    let due = s.pending_due(20_000, RETRY).unwrap();
    assert_eq!(numbers(&due), vec![(b, 1), (c, 1), (a, 1)]);
}

#[test]
fn equal_waiting_times_fall_back_to_show_id_then_number() {
    let mut s = store();
    let a = add_show(&s, "A");
    let b = add_show(&s, "B");
    let same = [sched(1, 0), sched(2, 0)];
    seed(&mut s, b, &same);
    seed(&mut s, a, &same);
    let due = s.pending_due(100_000, RETRY).unwrap();
    assert_eq!(numbers(&due), vec![(a, 1), (a, 2), (b, 1), (b, 2)]);
}

#[test]
fn grabbed_returns_episodes_of_every_show_enabled_or_not() {
    let mut s = store();
    let a = add_show(&s, "A");
    let b = add_show(&s, "B");
    seed(&mut s, a, &[sched(1, 0), sched(2, 0)]);
    seed(&mut s, b, &[sched(1, 0)]);
    s.set_state(a, 1, EpState::Grabbed).unwrap();
    s.set_state(b, 1, EpState::Grabbed).unwrap();
    s.set_enabled(b, false).unwrap();
    assert_eq!(numbers(&s.grabbed().unwrap()), vec![(a, 1), (b, 1)]);
    assert!(matches!(
        s.set_state(a, 99, EpState::Missed),
        Err(StoreError::NotFound(_))
    ));
}

#[test]
fn removing_a_show_without_a_grabbed_episode_deletes_it_and_its_episodes() {
    let mut s = store();
    let id = add_show(&s, "A");
    seed(&mut s, id, &[sched(1, 0), sched(2, 0)]);
    s.set_state(id, 1, EpState::Completed).unwrap();
    assert_eq!(s.remove_show(id).unwrap(), Removal::Deleted);
    assert!(s.get_show(id).unwrap().is_none());
    let left: i64 = s
        .conn
        .query_row("SELECT COUNT(*) FROM episodes", [], |r| r.get(0))
        .unwrap();
    assert_eq!(left, 0, "episodes cascade");
    assert!(matches!(s.remove_show(id), Err(StoreError::NotFound(_))));
}

#[test]
fn removing_a_show_with_a_grabbed_episode_archives_it_and_it_completes_later() {
    let mut s = store();
    let id = add_show(&s, "A");
    seed(&mut s, id, &[sched(1, 0), sched(2, 0), sched(3, 0)]);
    s.set_state(id, 1, EpState::Grabbed).unwrap();
    s.set_state(id, 3, EpState::Completed).unwrap();

    assert_eq!(s.remove_show(id).unwrap(), Removal::Archived);
    let show = s.get_show(id).unwrap().unwrap();
    assert!(show.archived && !show.enabled);
    assert!(s.list_shows(false).unwrap().is_empty());
    let left: Vec<(i32, EpState)> = s
        .episodes_for_show(id)
        .unwrap()
        .iter()
        .map(|e| (e.number, e.state))
        .collect();
    assert_eq!(
        left,
        vec![(1, EpState::Grabbed), (3, EpState::Completed)],
        "pending rows are gone"
    );
    assert_eq!(numbers(&s.grabbed().unwrap()), vec![(id, 1)]);
    assert!(s.pending_due(i64::MAX / 2, RETRY).unwrap().is_empty());

    assert_eq!(
        s.purge_archived().unwrap(),
        0,
        "still has a Grabbed episode"
    );
    s.set_state(id, 1, EpState::Completed).unwrap();
    assert_eq!(s.purge_archived().unwrap(), 1);
    assert!(s.get_show(id).unwrap().is_none());
}

#[test]
fn purge_keeps_live_shows_and_archived_shows_with_active_downloads() {
    let mut s = store();
    let live = add_show(&s, "Live");
    let busy = add_show(&s, "Busy");
    let idle = add_show(&s, "Idle");
    seed(&mut s, busy, &[sched(1, 0)]);
    s.set_state(busy, 1, EpState::Grabbed).unwrap();
    for id in [busy, idle] {
        let mut show = s.get_show(id).unwrap().unwrap();
        show.archived = true;
        s.update_show(&show).unwrap();
    }
    assert_eq!(s.purge_archived().unwrap(), 1);
    assert!(s.get_show(live).unwrap().is_some());
    assert!(s.get_show(busy).unwrap().is_some());
    assert!(s.get_show(idle).unwrap().is_none());
}

#[test]
fn an_episode_round_trips_through_save() {
    let mut s = store();
    let id = add_show(&s, "A");
    seed(&mut s, id, &[sched(1, 0)]);
    let mut ep = s.get_episode(id, 1).unwrap().unwrap();
    ep.state = EpState::Pending;
    ep.searches_completed = 4;
    ep.last_attempt_at = Some(123);
    ep.last_error = Some("uncertain: two seasons".into());
    ep.release_title = Some("[G] A - 01".into());
    ep.info_hash = Some("0123456789abcdef".into());
    ep.grabbed_at = Some(456);
    ep.pick_url = Some("https://example.invalid/a.torrent".into());
    ep.window_override_until = Some(789);
    ep.candidates = vec![Candidate {
        title: "[G] A S2 - 01".into(),
        info_hash: "ffff".into(),
        link: "https://example.invalid/b.torrent".into(),
        score: 0.8,
    }];
    s.save_episode(&ep).unwrap();
    assert_eq!(s.get_episode(id, 1).unwrap().unwrap(), ep);
    assert!(ep.has_stored_pick());

    let mut ghost = ep.clone();
    ghost.number = 77;
    assert!(matches!(
        s.save_episode(&ghost),
        Err(StoreError::NotFound(_))
    ));
}

#[test]
fn meta_values_can_be_set_replaced_and_read() {
    let s = store();
    assert_eq!(s.meta_get("refresh_backoff_until").unwrap(), None);
    s.meta_set("refresh_backoff_until", "100").unwrap();
    s.meta_set("refresh_backoff_until", "200").unwrap();
    s.meta_set("nyaa_backoff_until", "5").unwrap();
    assert_eq!(
        s.meta_get("refresh_backoff_until").unwrap().as_deref(),
        Some("200")
    );
    assert_eq!(
        s.meta_get("nyaa_backoff_until").unwrap().as_deref(),
        Some("5")
    );
}

#[test]
fn a_corrupt_stored_value_is_an_error_not_a_panic() {
    let s = store();
    let id = add_show(&s, "A");
    s.conn
        .execute("UPDATE shows SET aliases = 'not json' WHERE id = ?1", [id])
        .unwrap();
    assert!(s.get_show(id).is_err());
    s.conn
        .execute(
            "UPDATE shows SET aliases = '[]', track_from = 'sideways' WHERE id = ?1",
            [id],
        )
        .unwrap();
    assert!(s.get_show(id).is_err());
}

// ---- schedule refresh bookkeeping (D8) ----

const DAY_SECS: i64 = 86_400;

fn show_with(store: &Store, refreshed: Option<i64>, attempted: Option<i64>, failures: u32) -> i64 {
    let mut show = Show::new("S");
    show.schedule_refreshed_at = refreshed;
    show.schedule_attempted_at = attempted;
    show.schedule_failures = failures;
    store.insert_show(&show).unwrap()
}

fn candidate_ids(store: &Store, now: i64) -> Vec<i64> {
    store
        .refresh_candidates(now, 100, 24)
        .unwrap()
        .iter()
        .map(|s| s.id)
        .collect()
}

#[test]
fn only_enabled_stale_shows_are_candidates() {
    let s = store();
    let never = show_with(&s, None, None, 0);
    let fresh = show_with(&s, Some(1_000_000), Some(1_000_000), 0);
    let stale = show_with(
        &s,
        Some(1_000_000 - DAY_SECS),
        Some(1_000_000 - DAY_SECS),
        0,
    );
    let off = show_with(&s, None, None, 0);
    let gone = show_with(&s, None, None, 0);
    s.set_enabled(off, false).unwrap();
    let mut archived = s.get_show(gone).unwrap().unwrap();
    archived.archived = true;
    s.update_show(&archived).unwrap();

    assert_eq!(candidate_ids(&s, 1_000_000), vec![never, stale]);
    assert!(!candidate_ids(&s, 1_000_000).contains(&fresh));
    assert!(candidate_ids(&s, 1_000_000 + DAY_SECS - 1).contains(&never));
    assert!(!candidate_ids(&s, 1_000_000 + DAY_SECS - 1).contains(&fresh));
    assert!(
        candidate_ids(&s, 1_000_000 + DAY_SECS).contains(&fresh),
        "stale at exactly 24 hours"
    );
}

#[test]
fn the_failure_backoff_grows_from_an_hour_and_is_capped_at_the_refresh_interval() {
    let s = store();
    let attempted = 5_000_000;
    // failures -> seconds to wait after the last attempt, with a 24 h refresh interval
    let expected = [
        (1, 3_600),
        (2, 7_200),
        (3, 14_400),
        (4, 28_800),
        (5, 57_600),
        (6, DAY_SECS),
        (7, DAY_SECS),
        (30, DAY_SECS),
    ];
    for (failures, wait) in expected {
        let id = show_with(&s, None, Some(attempted), failures);
        let at = |now: i64| candidate_ids(&s, now).contains(&id);
        assert!(
            !at(attempted + wait - 1),
            "{failures} failures: still waiting"
        );
        assert!(
            at(attempted + wait),
            "{failures} failures: eligible after {wait} s"
        );
    }
}

#[test]
fn no_wait_applies_while_there_are_no_failures() {
    let s = store();
    let id = show_with(&s, None, Some(5_000_000), 0);
    assert!(candidate_ids(&s, 5_000_000).contains(&id));
}

#[test]
fn the_backoff_cap_follows_the_configured_refresh_interval() {
    let s = store();
    let id = show_with(&s, None, Some(1_000), 10);
    let eligible = |now: i64, hours: u32| {
        s.refresh_candidates(now, 10, hours)
            .unwrap()
            .iter()
            .any(|show| show.id == id)
    };
    assert!(!eligible(1_000 + 6 * 3600 - 1, 6));
    assert!(eligible(1_000 + 6 * 3600, 6));
}

#[test]
fn candidates_are_ordered_by_last_attempt_and_limited() {
    let s = store();
    let recent = show_with(&s, None, Some(900), 0);
    let never_a = show_with(&s, None, None, 0);
    let oldest = show_with(&s, None, Some(100), 0);
    let never_b = show_with(&s, None, None, 0);
    let tie_a = show_with(&s, None, Some(500), 0);
    let tie_b = show_with(&s, None, Some(500), 0);
    let all = s.refresh_candidates(10_000_000, 100, 24).unwrap();
    let ids: Vec<i64> = all.iter().map(|x| x.id).collect();
    assert_eq!(ids, vec![never_a, never_b, oldest, tie_a, tie_b, recent]);
    let limited = s.refresh_candidates(10_000_000, 3, 24).unwrap();
    assert_eq!(
        limited.iter().map(|x| x.id).collect::<Vec<_>>(),
        vec![never_a, never_b, oldest]
    );
}

#[test]
fn refresh_outcomes_update_only_the_fields_they_should() {
    let s = store();
    let id = show_with(&s, Some(10), Some(10), 2);
    s.record_refresh_outcome(id, 500, RefreshOutcome::Interrupted)
        .unwrap();
    let a = s.get_show(id).unwrap().unwrap();
    assert_eq!(
        (
            a.schedule_refreshed_at,
            a.schedule_attempted_at,
            a.schedule_failures
        ),
        (Some(10), Some(500), 2)
    );

    s.record_refresh_outcome(id, 600, RefreshOutcome::Failure)
        .unwrap();
    let b = s.get_show(id).unwrap().unwrap();
    assert_eq!(
        (
            b.schedule_refreshed_at,
            b.schedule_attempted_at,
            b.schedule_failures
        ),
        (Some(10), Some(600), 3)
    );

    s.record_refresh_outcome(id, 700, RefreshOutcome::Success)
        .unwrap();
    let c = s.get_show(id).unwrap().unwrap();
    assert_eq!(
        (
            c.schedule_refreshed_at,
            c.schedule_attempted_at,
            c.schedule_failures
        ),
        (Some(700), Some(700), 0)
    );
    assert!(matches!(
        s.record_refresh_outcome(999, 1, RefreshOutcome::Success),
        Err(StoreError::NotFound(_))
    ));
}
