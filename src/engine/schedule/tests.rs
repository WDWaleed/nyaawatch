use std::sync::{Arc, Mutex};

use chrono_tz::America::New_York;
use chrono_tz::Tz;

use super::*;
use crate::clock::FakeClock;
use crate::providers::{MediaHit, ShowTitles};
use crate::store::EpState;

/// 2027-01-15 08:00:00 UTC, a Friday.
const T0: i64 = 1_800_000_000;
const DAY: i64 = 86_400;
const WEEK: i64 = 7 * DAY;

#[derive(Clone, Debug)]
struct Call {
    id: u32,
    by_mal: bool,
    min_episode: Option<i32>,
    remaining: Duration,
}

type Handler = Box<dyn Fn(&Call) -> Result<Option<ShowSchedule>> + Send + Sync>;

#[derive(Default)]
struct FakeProvider {
    handler: Mutex<Option<Handler>>,
    calls: Mutex<Vec<Call>>,
}

impl FakeProvider {
    fn set(&self, handler: impl Fn(&Call) -> Result<Option<ShowSchedule>> + Send + Sync + 'static) {
        *self.handler.lock().unwrap() = Some(Box::new(handler));
    }

    fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }

    fn call_ids(&self) -> Vec<u32> {
        self.calls().iter().map(|c| c.id).collect()
    }

    fn clear(&self) {
        self.calls.lock().unwrap().clear();
    }

    fn answer(&self, call: Call) -> Result<Option<ShowSchedule>> {
        self.calls.lock().unwrap().push(call.clone());
        let handler = self.handler.lock().unwrap();
        (handler.as_ref().expect("no handler set"))(&call)
    }
}

impl ScheduleProvider for FakeProvider {
    fn find_by_mal_id(
        &self,
        mal_id: u32,
        min_episode: Option<i32>,
        d: &Deadline,
    ) -> Result<Option<ShowSchedule>> {
        self.answer(Call {
            id: mal_id,
            by_mal: true,
            min_episode,
            remaining: d.remaining(),
        })
    }

    fn find_by_anilist_id(
        &self,
        anilist_id: u32,
        min_episode: Option<i32>,
        d: &Deadline,
    ) -> Result<Option<ShowSchedule>> {
        self.answer(Call {
            id: anilist_id,
            by_mal: false,
            min_episode,
            remaining: d.remaining(),
        })
    }

    fn search_title(&self, _query: &str, _d: &Deadline) -> Result<Vec<MediaHit>> {
        Ok(Vec::new())
    }
}

fn sched(anilist_id: u32, eps: &[(i32, i64)]) -> ShowSchedule {
    ShowSchedule {
        anilist_id,
        mal_id: Some(anilist_id + 1000),
        titles: ShowTitles {
            romaji: Some(format!("Show {anilist_id}")),
            english: Some(format!("English {anilist_id}")),
            native: None,
            synonyms: Vec::new(),
        },
        status: MediaStatus::Releasing,
        format: Some("TV".into()),
        total_episodes: Some(12),
        next_airing: None,
        episodes: eps.to_vec(),
    }
}

struct Rig {
    store: Store,
    clock: Arc<FakeClock>,
    config: Config,
    provider: Arc<FakeProvider>,
}

impl Rig {
    fn new() -> Rig {
        Rig {
            store: Store::open_in_memory().unwrap(),
            clock: Arc::new(FakeClock::new(T0)),
            config: Config::default(),
            provider: Arc::new(FakeProvider::default()),
        }
    }

    fn deadline(&self, secs: u64) -> Deadline {
        Deadline::new(self.clock.clone(), Duration::from_secs(secs))
    }

    fn svc(&mut self) -> ScheduleService<'_> {
        ScheduleService {
            store: &mut self.store,
            provider: &*self.provider,
            clock: &*self.clock,
            config: &self.config,
        }
    }

    fn refresh(&mut self, id: i64) -> Result<RefreshReport> {
        let d = self.deadline(240);
        self.svc().refresh_show(id, &d)
    }

    fn stale_with(&mut self, tick_secs: u64) -> StaleReport {
        let d = self.deadline(tick_secs);
        self.svc().refresh_stale_shows(&d).unwrap()
    }

    fn stale(&mut self) -> StaleReport {
        self.stale_with(240)
    }

    fn add(&self, title: &str, anilist_id: u32) -> i64 {
        let mut show = Show::new(title);
        show.anilist_id = Some(anilist_id);
        self.store.insert_show(&show).unwrap()
    }

    fn show(&self, id: i64) -> Show {
        self.store.get_show(id).unwrap().unwrap()
    }

    fn episode(&self, show: i64, number: i32) -> crate::store::Episode {
        self.store.get_episode(show, number).unwrap().unwrap()
    }
}

fn local(zone: Tz, unix: i64) -> String {
    use chrono::TimeZone;
    zone.timestamp_opt(unix, 0)
        .unwrap()
        .format("%a %Y-%m-%d %H:%M")
        .to_string()
}

fn new_york(y: i32, m: u32, d: u32, h: u32, min: u32) -> i64 {
    use chrono::TimeZone;
    New_York
        .with_ymd_and_hms(y, m, d, h, min, 0)
        .unwrap()
        .timestamp()
}

// ---------------------------------------------------------------- episodes from the provider

#[test]
fn episodes_get_the_effective_delay_and_window() {
    let mut rig = Rig::new();
    let a = rig.add("A", 1);
    let mut b = Show::new("B");
    b.anilist_id = Some(2);
    b.delay_minutes = Some(0);
    let b = rig.store.insert_show(&b).unwrap();
    rig.provider
        .set(|c| Ok(Some(sched(c.id, &[(1, T0 + 100)]))));

    rig.refresh(a).unwrap();
    rig.refresh(b).unwrap();

    let ea = rig.episode(a, 1);
    assert_eq!(ea.airing_at, T0 + 100);
    assert_eq!(
        ea.due_at,
        T0 + 100 + 20 * 60,
        "the global delay of 20 minutes"
    );
    assert_eq!(ea.window_ends_at, ea.due_at + 12 * 3600);
    let eb = rig.episode(b, 1);
    assert_eq!(
        eb.due_at,
        T0 + 100,
        "a per-show delay of 0 beats the global one"
    );
    assert_eq!(eb.window_ends_at, T0 + 100 + 12 * 3600);
}

#[test]
fn refreshing_twice_changes_nothing_the_second_time() {
    let mut rig = Rig::new();
    let id = rig.add("A", 1);
    rig.provider.set(|c| {
        Ok(Some(sched(
            c.id,
            &[(1, T0 + 100), (2, T0 + 200), (3, T0 + 300)],
        )))
    });
    let first = rig.refresh(id).unwrap();
    assert_eq!(first.upsert.inserted, 3);
    let before = rig.store.episodes_for_show(id).unwrap();
    let second = rig.refresh(id).unwrap();
    assert_eq!(second.upsert, UpsertReport::default());
    assert_eq!(rig.store.episodes_for_show(id).unwrap(), before);
}

#[test]
fn stored_numbers_are_the_providers_whatever_the_offset() {
    let mut rig = Rig::new();
    let mut show = Show::new("Split cour");
    show.anilist_id = Some(5);
    show.episode_offset = 12;
    let id = rig.store.insert_show(&show).unwrap();
    rig.provider
        .set(|c| Ok(Some(sched(c.id, &[(1, T0 + 100), (2, T0 + 200)]))));
    rig.refresh(id).unwrap();
    let numbers: Vec<i32> = rig
        .store
        .episodes_for_show(id)
        .unwrap()
        .iter()
        .map(|e| e.number)
        .collect();
    assert_eq!(
        numbers,
        vec![1, 2],
        "the offset is applied at search time only"
    );
    rig.refresh(id).unwrap();
    assert_eq!(rig.store.episodes_for_show(id).unwrap().len(), 2);
}

#[test]
fn only_episodes_from_first_episode_on_are_created_and_the_provider_is_told_the_minimum() {
    let mut rig = Rig::new();
    let mut show = Show::new("Late start");
    show.anilist_id = Some(7);
    show.first_episode = 7;
    let id = rig.store.insert_show(&show).unwrap();
    // Episode 7 aired between two refreshes; it is still created.
    rig.provider.set(|c| {
        Ok(Some(sched(
            c.id,
            &[(7, T0 - 3 * DAY), (8, T0 + 4 * DAY), (9, T0 + 11 * DAY)],
        )))
    });
    rig.refresh(id).unwrap();
    let numbers: Vec<i32> = rig
        .store
        .episodes_for_show(id)
        .unwrap()
        .iter()
        .map(|e| e.number)
        .collect();
    assert_eq!(numbers, vec![7, 8, 9]);
    assert_eq!(rig.provider.calls()[0].min_episode, Some(7));
}

#[test]
fn a_moved_air_time_resets_a_pending_episode_and_leaves_finished_ones_alone() {
    let mut rig = Rig::new();
    let id = rig.add("A", 1);
    rig.provider.set(|c| {
        Ok(Some(sched(
            c.id,
            &[(1, T0 + 100), (2, T0 + 200), (3, T0 + 300)],
        )))
    });
    rig.refresh(id).unwrap();
    rig.store.set_state(id, 1, EpState::Grabbed).unwrap();
    let mut attempted = rig.episode(id, 2);
    attempted.searches_completed = 2;
    attempted.last_attempt_at = Some(T0 + 5_000);
    attempted.last_error = Some("not found".into());
    rig.store.save_episode(&attempted).unwrap();

    let moved = T0 + 7 * DAY;
    rig.provider
        .set(move |c| Ok(Some(sched(c.id, &[(1, moved), (2, moved), (3, T0 + 300)]))));
    rig.refresh(id).unwrap();

    assert_eq!(
        rig.episode(id, 1).airing_at,
        T0 + 100,
        "a Grabbed row is never modified"
    );
    let two = rig.episode(id, 2);
    assert_eq!(two.airing_at, moved);
    assert_eq!(
        (two.searches_completed, two.last_attempt_at, two.last_error),
        (0, None, None)
    );
    assert_eq!(rig.episode(id, 3).airing_at, T0 + 300);
}

#[test]
fn a_missed_episode_comes_back_when_its_air_time_moved_past_the_old_window() {
    let mut rig = Rig::new();
    let id = rig.add("A", 1);
    rig.provider
        .set(|c| Ok(Some(sched(c.id, &[(1, T0 + 100)]))));
    rig.refresh(id).unwrap();
    let mut ep = rig.episode(id, 1);
    ep.state = EpState::Missed;
    ep.searches_completed = 3;
    rig.store.save_episode(&ep).unwrap();

    let later = ep.window_ends_at + 3600;
    rig.provider
        .set(move |c| Ok(Some(sched(c.id, &[(1, later)]))));
    let report = rig.refresh(id).unwrap();
    assert_eq!(report.upsert.revived, 1);
    let back = rig.episode(id, 1);
    assert_eq!(
        (back.state, back.airing_at, back.searches_completed),
        (EpState::Pending, later, 0)
    );
}

#[test]
fn a_retry_window_survives_a_refresh_even_when_the_times_change() {
    let mut rig = Rig::new();
    let id = rig.add("A", 1);
    rig.provider
        .set(|c| Ok(Some(sched(c.id, &[(1, T0 + 100)]))));
    rig.refresh(id).unwrap();
    let mut ep = rig.episode(id, 1);
    ep.window_override_until = Some(T0 + 50_000);
    rig.store.save_episode(&ep).unwrap();

    rig.config.general.delay_minutes = 0;
    rig.refresh(id).unwrap();
    let after = rig.episode(id, 1);
    assert_eq!(after.due_at, T0 + 100, "the new delay applies");
    assert_eq!(after.window_override_until, Some(T0 + 50_000));
}

#[test]
fn a_show_known_only_by_its_mal_id_is_looked_up_by_it_and_remembers_the_anilist_id() {
    let mut rig = Rig::new();
    let mut show = Show::new("A");
    show.mal_id = Some(1061);
    let id = rig.store.insert_show(&show).unwrap();
    rig.provider.set(|_| Ok(Some(sched(61, &[(1, T0 + 100)]))));

    rig.refresh(id).unwrap();
    assert_eq!(rig.show(id).anilist_id, Some(61));
    rig.refresh(id).unwrap();
    let calls = rig.provider.calls();
    assert!(calls[0].by_mal && calls[0].id == 1061);
    assert!(
        !calls[1].by_mal && calls[1].id == 61,
        "the AniList id is used once it is known"
    );
}

#[test]
fn a_show_the_provider_does_not_know_is_a_counted_failure() {
    let mut rig = Rig::new();
    let id = rig.add("Mystery", 9);
    rig.provider.set(|_| Ok(None));
    let err = rig.refresh(id).unwrap_err();
    assert!(matches!(err, Error::NotFound(_)), "{err:?}");
    let show = rig.show(id);
    assert_eq!(
        (
            show.schedule_refreshed_at,
            show.schedule_attempted_at,
            show.schedule_failures
        ),
        (None, Some(T0), 1)
    );
}

#[test]
fn a_show_without_any_id_or_manual_schedule_cannot_be_refreshed() {
    let mut rig = Rig::new();
    let id = rig.store.insert_show(&Show::new("Nowhere")).unwrap();
    rig.provider
        .set(|_| panic!("the provider must not be asked"));
    let err = rig.refresh(id).unwrap_err();
    assert!(matches!(err, Error::Other(_)), "{err:?}");
    assert_eq!(rig.show(id).schedule_failures, 1);
}

// ---------------------------------------------------------------- how a refresh ends (D8)

#[test]
fn a_failed_refresh_leaves_the_schedule_alone_and_moves_the_show_to_the_back() {
    let mut rig = Rig::new();
    let id = rig.add("A", 1);
    rig.provider
        .set(|c| Ok(Some(sched(c.id, &[(1, T0 + 100), (2, T0 + 200)]))));
    rig.refresh(id).unwrap();
    let stamped = rig.show(id).schedule_refreshed_at;
    assert_eq!(stamped, Some(T0));
    let before = rig.store.episodes_for_show(id).unwrap();

    rig.clock.advance(30 * 3600);
    rig.provider
        .set(|_| Err(Error::Api("page 2 failed".into())));
    assert!(rig.refresh(id).is_err());

    let show = rig.show(id);
    assert_eq!(
        show.schedule_refreshed_at, stamped,
        "never stamped as complete"
    );
    assert_eq!(show.schedule_attempted_at, Some(T0 + 30 * 3600));
    assert_eq!(show.schedule_failures, 1);
    assert_eq!(rig.store.episodes_for_show(id).unwrap(), before);
}

#[test]
fn an_interrupted_refresh_only_changes_the_attempt_time() {
    let mut rig = Rig::new();
    let id = rig.add("A", 1);
    rig.provider.set(|_| Err(Error::Interrupted));
    assert!(matches!(rig.refresh(id), Err(Error::Interrupted)));
    let show = rig.show(id);
    assert_eq!(
        (
            show.schedule_refreshed_at,
            show.schedule_attempted_at,
            show.schedule_failures
        ),
        (None, Some(T0), 0)
    );
}

#[test]
fn a_success_clears_the_failure_count() {
    let mut rig = Rig::new();
    let id = rig.add("A", 1);
    let mut show = rig.show(id);
    show.schedule_failures = 4;
    show.schedule_attempted_at = Some(T0 - 10);
    rig.store.update_show(&show).unwrap();
    rig.provider
        .set(|c| Ok(Some(sched(c.id, &[(1, T0 + 100)]))));
    rig.refresh(id).unwrap();
    assert_eq!(rig.show(id).schedule_failures, 0);
}

#[test]
fn an_empty_answer_never_deletes_episodes_but_a_real_one_prunes_vanished_ones() {
    let mut rig = Rig::new();
    let id = rig.add("A", 1);
    rig.provider
        .set(|c| Ok(Some(sched(c.id, &[(5, T0 + 100), (6, T0 + 200)]))));
    rig.refresh(id).unwrap();

    rig.provider.set(|c| Ok(Some(sched(c.id, &[]))));
    let report = rig.refresh(id).unwrap();
    assert_eq!(report.upsert.deleted, 0);
    assert_eq!(rig.store.episodes_for_show(id).unwrap().len(), 2);

    rig.provider
        .set(|c| Ok(Some(sched(c.id, &[(6, T0 + 200)]))));
    let report = rig.refresh(id).unwrap();
    assert_eq!(report.upsert.deleted, 1);
    let left: Vec<i32> = rig
        .store
        .episodes_for_show(id)
        .unwrap()
        .iter()
        .map(|e| e.number)
        .collect();
    assert_eq!(left, vec![6]);
}

// ---------------------------------------------------------------- aliases (D32)

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

#[test]
fn aliases_skip_the_primary_title_and_repeats_ignoring_case() {
    let merged = merge_aliases(
        "Sousou no Frieren",
        &strings(&["Frieren"]),
        &strings(&[
            "sousou no frieren",
            " FRIEREN ",
            "Frieren: Beyond Journey's End",
            "",
            "  ",
        ]),
    );
    assert_eq!(
        merged,
        strings(&["Frieren", "Frieren: Beyond Journey's End"])
    );
}

#[test]
fn aliases_are_capped_and_user_aliases_come_first() {
    let user = strings(&["My alias"]);
    let provider = strings(&["a", "b", "c", "d", "e", "f"]);
    let merged = merge_aliases("Primary", &user, &provider);
    assert_eq!(merged.len(), MAX_ALIASES);
    assert_eq!(merged[0], "My alias");
    assert_eq!(merged[4], "d");

    let full = strings(&["1", "2", "3", "4", "5"]);
    assert_eq!(
        merge_aliases("P", &full, &provider),
        full,
        "provider titles never push existing ones out"
    );
    let too_many = strings(&["1", "2", "3", "4", "5", "6", "7"]);
    assert_eq!(merge_aliases("P", &too_many, &[]).len(), MAX_ALIASES);
}

#[test]
fn a_refresh_merges_the_providers_titles_once() {
    let mut rig = Rig::new();
    let id = rig.add("Show 1", 1);
    rig.provider
        .set(|c| Ok(Some(sched(c.id, &[(1, T0 + 100)]))));
    let first = rig.refresh(id).unwrap();
    assert_eq!(first.aliases_added, 1);
    assert_eq!(rig.show(id).aliases, strings(&["English 1"]));
    let second = rig.refresh(id).unwrap();
    assert_eq!(second.aliases_added, 0);
    assert_eq!(rig.show(id).aliases, strings(&["English 1"]));
}

#[test]
fn merging_provider_data_keeps_an_edit_made_since_the_show_was_read() {
    let mut rig = Rig::new();
    let id = rig.add("Show 1", 1);
    // The show was read before the network call; this edit lands while the call is running.
    let mut edited = rig.show(id);
    edited.search_query = Some("custom".into());
    edited.groups = Some(vec!["Judas".into()]);
    rig.store.update_show(&edited).unwrap();

    let added = rig.svc().merge_provider_data(id, &sched(1, &[])).unwrap();

    assert_eq!(added, 1);
    let show = rig.show(id);
    assert_eq!(show.search_query.as_deref(), Some("custom"));
    assert_eq!(show.groups, Some(vec!["Judas".to_string()]));
    assert_eq!(show.aliases, strings(&["English 1"]));
}
// ---------------------------------------------------------------- the first episode (D20)

fn upcoming(status: MediaStatus, next: Option<(i32, i64)>) -> ShowSchedule {
    ShowSchedule {
        status,
        next_airing: next,
        ..sched(1, &[])
    }
}

#[test]
fn track_from_is_resolved_to_a_number() {
    let airing = upcoming(MediaStatus::Releasing, Some((7, T0)));
    assert_eq!(
        resolve_first_episode(TrackFrom::NextAiring, &airing, None).unwrap(),
        7
    );
    assert_eq!(
        resolve_first_episode(TrackFrom::AfterWatched, &airing, Some(5)).unwrap(),
        6
    );
    assert_eq!(
        resolve_first_episode(TrackFrom::AfterWatched, &airing, None).unwrap(),
        1
    );
    assert_eq!(
        resolve_first_episode(TrackFrom::Episode(9), &airing, None).unwrap(),
        9
    );
    assert_eq!(
        resolve_first_episode(TrackFrom::Episode(0), &airing, None).unwrap(),
        1
    );
}

#[test]
fn next_airing_without_a_next_episode_is_explained_not_guessed() {
    let announced = upcoming(MediaStatus::NotYetReleased, None);
    assert_eq!(
        resolve_first_episode(TrackFrom::NextAiring, &announced, None).unwrap(),
        1
    );

    let finished = upcoming(MediaStatus::Finished, None);
    let err = resolve_first_episode(TrackFrom::NextAiring, &finished, None).unwrap_err();
    assert!(err.to_string().contains("finished airing"), "{err}");
    assert!(resolve_first_episode(TrackFrom::Episode(3), &finished, None).is_ok());
    assert_eq!(
        resolve_first_episode(TrackFrom::AfterWatched, &finished, Some(10)).unwrap(),
        11
    );

    let hiatus = upcoming(MediaStatus::Hiatus, None);
    let err = resolve_first_episode(TrackFrom::NextAiring, &hiatus, None).unwrap_err();
    assert!(err.to_string().contains("no upcoming episode"), "{err}");
}

// ---------------------------------------------------------------- manual schedules (D18)

fn friday_tokyo() -> ManualSchedule {
    ManualSchedule {
        weekday: 5,
        time: "23:00".into(),
        zone: "Asia/Tokyo".into(),
        next_episode: 4,
    }
}

#[test]
fn a_new_manual_schedule_gets_four_weekly_episodes_from_the_given_number() {
    let eps = generate_manual_episodes(&friday_tokyo(), &[], T0).unwrap();
    // Friday 2027-01-15 23:00 JST is 14:00 UTC, six hours after T0.
    let first = T0 + 6 * 3600;
    assert_eq!(
        eps,
        vec![
            (4, first),
            (5, first + WEEK),
            (6, first + 2 * WEEK),
            (7, first + 3 * WEEK)
        ]
    );
}

#[test]
fn the_next_occurrence_is_strictly_after_now() {
    let at = T0 + 6 * 3600;
    let eps = generate_manual_episodes(&friday_tokyo(), &[], at).unwrap();
    assert_eq!(
        eps[0],
        (4, at + WEEK),
        "an episode that airs this very second is not the next one"
    );
    let eps = generate_manual_episodes(&friday_tokyo(), &[], at - 1).unwrap();
    assert_eq!(eps[0], (4, at));
}

#[test]
fn a_manual_schedule_is_topped_up_week_after_week_without_any_request() {
    let mut rig = Rig::new();
    let mut show = Show::new("Manual");
    show.manual = Some(friday_tokyo());
    show.first_episode = 4;
    show.delay_minutes = Some(10);
    let id = rig.store.insert_show(&show).unwrap();
    rig.provider
        .set(|_| panic!("a manual schedule makes no request"));

    let report = rig.refresh(id).unwrap();
    assert!(report.manual);
    assert_eq!(report.upsert.inserted, 4);
    let first = T0 + 6 * 3600;
    assert_eq!(rig.episode(id, 4).airing_at, first);
    assert_eq!(
        rig.episode(id, 4).due_at,
        first + 600,
        "the per-show delay applies"
    );
    assert_eq!(rig.show(id).schedule_refreshed_at, Some(T0));

    // Fifteen days later three episodes have aired and one is left in the future.
    rig.clock.advance(15 * DAY);
    let report = rig.refresh(id).unwrap();
    assert_eq!(report.upsert.inserted, 3);
    let numbers: Vec<i32> = rig
        .store
        .episodes_for_show(id)
        .unwrap()
        .iter()
        .map(|e| e.number)
        .collect();
    assert_eq!(numbers, (4..=10).collect::<Vec<_>>());
    let now = rig.clock.now();
    let future = rig
        .store
        .episodes_for_show(id)
        .unwrap()
        .iter()
        .filter(|e| e.airing_at > now)
        .count();
    assert_eq!(future, MANUAL_FUTURE_EPISODES);

    let again = rig.refresh(id).unwrap();
    assert_eq!(again.upsert.inserted, 0, "nothing more is needed");
    assert!(rig.provider.calls().is_empty());
}

#[test]
fn a_manual_schedule_follows_a_changed_delay() {
    let mut rig = Rig::new();
    let mut show = Show::new("Manual");
    show.manual = Some(friday_tokyo());
    show.first_episode = 4;
    let id = rig.store.insert_show(&show).unwrap();
    rig.refresh(id).unwrap();
    assert_eq!(rig.episode(id, 4).due_at, T0 + 6 * 3600 + 20 * 60);
    rig.config.general.delay_minutes = 5;
    rig.refresh(id).unwrap();
    assert_eq!(rig.episode(id, 4).due_at, T0 + 6 * 3600 + 5 * 60);
}

#[test]
fn a_manual_schedule_keeps_its_wall_clock_time_across_the_spring_clock_change() {
    let manual = ManualSchedule {
        weekday: 7,
        time: "23:00".into(),
        zone: "America/New_York".into(),
        next_episode: 1,
    };
    let first = new_york(2027, 3, 7, 23, 0);
    let eps = generate_manual_episodes(&manual, &[(1, first)], first - 100 * 3600).unwrap();
    let shown: Vec<String> = eps.iter().map(|(_, at)| local(New_York, *at)).collect();
    assert_eq!(
        shown,
        vec![
            "Sun 2027-03-14 23:00",
            "Sun 2027-03-21 23:00",
            "Sun 2027-03-28 23:00"
        ]
    );
    assert_eq!(
        eps[0].1 - first,
        WEEK - 3600,
        "the week of the change is an hour shorter in UTC"
    );
    assert_eq!(eps[1].1 - eps[0].1, WEEK);
    assert_eq!(eps.iter().map(|e| e.0).collect::<Vec<_>>(), vec![2, 3, 4]);
}

#[test]
fn a_manual_schedule_keeps_its_wall_clock_time_across_the_autumn_clock_change() {
    let manual = ManualSchedule {
        weekday: 7,
        time: "23:00".into(),
        zone: "America/New_York".into(),
        next_episode: 1,
    };
    let first = new_york(2027, 10, 31, 23, 0);
    let eps = generate_manual_episodes(&manual, &[(1, first)], first - 100 * 3600).unwrap();
    assert_eq!(local(New_York, eps[0].1), "Sun 2027-11-07 23:00");
    assert_eq!(
        eps[0].1 - first,
        WEEK + 3600,
        "the week of the change is an hour longer in UTC"
    );
}

#[test]
fn a_time_that_does_not_exist_moves_forward_and_the_next_week_does_not_drift() {
    let manual = ManualSchedule {
        weekday: 7,
        time: "02:30".into(),
        zone: "America/New_York".into(),
        next_episode: 1,
    };
    let first = new_york(2027, 3, 7, 2, 30);
    let eps = generate_manual_episodes(&manual, &[(1, first)], first - 100 * 3600).unwrap();
    assert_eq!(
        local(New_York, eps[0].1),
        "Sun 2027-03-14 03:30",
        "02:30 is skipped by the clock change"
    );
    assert_eq!(
        local(New_York, eps[1].1),
        "Sun 2027-03-21 02:30",
        "the nominal time comes back"
    );
}

#[test]
fn a_time_that_happens_twice_takes_the_first() {
    let manual = ManualSchedule {
        weekday: 7,
        time: "01:30".into(),
        zone: "America/New_York".into(),
        next_episode: 1,
    };
    let first = new_york(2027, 10, 31, 1, 30);
    let eps = generate_manual_episodes(&manual, &[(1, first)], first - 100 * 3600).unwrap();
    // 2027-11-07 01:30 EDT (the first of the two) is 05:30 UTC.
    let expected = chrono::NaiveDate::from_ymd_opt(2027, 11, 7)
        .unwrap()
        .and_hms_opt(5, 30, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    assert_eq!(eps[0].1, expected);
}

#[test]
fn an_invalid_manual_schedule_is_an_error() {
    let mut bad = friday_tokyo();
    bad.zone = "Mars/Olympus".into();
    assert!(generate_manual_episodes(&bad, &[], T0).is_err());
    let mut bad = friday_tokyo();
    bad.weekday = 0;
    assert!(generate_manual_episodes(&bad, &[], T0).is_err());
    bad.weekday = 8;
    assert!(generate_manual_episodes(&bad, &[], T0).is_err());
    let mut bad = friday_tokyo();
    bad.time = "25:99".into();
    assert!(generate_manual_episodes(&bad, &[], T0).is_err());
}

#[test]
fn a_manual_show_is_refreshed_by_the_stale_pass_without_a_request() {
    let mut rig = Rig::new();
    let mut show = Show::new("Manual");
    show.manual = Some(friday_tokyo());
    show.first_episode = 4;
    let id = rig.store.insert_show(&show).unwrap();
    rig.provider.set(|_| panic!("no request for a manual show"));
    let report = rig.stale();
    assert_eq!(report.refreshed, vec![id]);
    assert_eq!(rig.store.episodes_for_show(id).unwrap().len(), 4);
}

// ---------------------------------------------------------------- the stale pass (D8, D31)

fn ok_provider(rig: &Rig) {
    rig.provider
        .set(|c| Ok(Some(sched(c.id, &[(1, T0 + 100)]))));
}

#[test]
fn twenty_five_stale_shows_are_refreshed_ten_per_call_in_turn() {
    let mut rig = Rig::new();
    for i in 1..=25 {
        rig.add(&format!("S{i}"), i);
    }
    ok_provider(&rig);

    let first = rig.stale();
    assert_eq!(first.refreshed.len(), 10);
    assert_eq!(rig.provider.call_ids(), (1..=10).collect::<Vec<u32>>());
    rig.provider.clear();
    let second = rig.stale();
    assert_eq!(second.refreshed.len(), 10);
    assert_eq!(rig.provider.call_ids(), (11..=20).collect::<Vec<u32>>());
    rig.provider.clear();
    let third = rig.stale();
    assert_eq!(third.refreshed.len(), 5);
    assert_eq!(rig.provider.call_ids(), (21..=25).collect::<Vec<u32>>());
    rig.provider.clear();
    let fourth = rig.stale();
    assert!(
        fourth.refreshed.is_empty() && fourth.failed.is_empty(),
        "everything is fresh"
    );
    assert!(rig.provider.calls().is_empty());
}

#[test]
fn twelve_failing_shows_never_starve_the_healthy_ones() {
    let mut rig = Rig::new();
    for i in 1..=15 {
        rig.add(&format!("S{i}"), i);
    }
    rig.provider.set(|c| {
        if c.id <= 12 {
            Err(Error::Api("boom".into()))
        } else {
            Ok(Some(sched(c.id, &[(1, T0 + 100)])))
        }
    });

    let first = rig.stale();
    assert_eq!(first.failed.len(), 10);
    assert!(first.refreshed.is_empty());
    rig.provider.clear();

    let second = rig.stale();
    assert_eq!(
        rig.provider.call_ids(),
        vec![11, 12, 13, 14, 15],
        "the failing ones wait for their backoff"
    );
    assert_eq!(
        second.refreshed.len(),
        3,
        "the healthy shows get their turn at once"
    );
    assert_eq!(second.failed.len(), 2);
    for id in 13..=15 {
        assert!(rig.show(id).schedule_refreshed_at.is_some());
    }

    rig.provider.clear();
    rig.clock.advance(3600);
    rig.stale();
    assert_eq!(
        rig.provider.call_ids(),
        (1..=10).collect::<Vec<u32>>(),
        "after an hour the failing ones are tried again, oldest first"
    );
    assert_eq!(rig.show(1).schedule_failures, 2);
}

#[test]
fn a_429_sets_the_global_backoff_stops_the_pass_and_blocks_later_ticks() {
    let mut rig = Rig::new();
    for i in 1..=3 {
        rig.add(&format!("S{i}"), i);
    }
    rig.provider.set(|c| {
        if c.id == 1 {
            Err(Error::RateLimited {
                retry_after: Duration::from_secs(300),
            })
        } else {
            Ok(Some(sched(c.id, &[(1, T0 + 100)])))
        }
    });

    let report = rig.stale();
    assert_eq!(report.failed, vec![1]);
    assert_eq!(report.backoff_until, Some(T0 + 300));
    assert_eq!(
        rig.provider.call_ids(),
        vec![1],
        "the other shows were not tried"
    );
    assert_eq!(
        rig.store.meta_get(REFRESH_BACKOFF_KEY).unwrap().as_deref(),
        Some("1800000300")
    );

    rig.provider.clear();
    rig.clock.advance(100);
    let blocked = rig.stale();
    assert_eq!(
        blocked.skipped,
        Some(SkipReason::Backoff { until: T0 + 300 })
    );
    assert!(
        rig.provider.calls().is_empty(),
        "no request while the backoff lasts"
    );

    rig.clock.advance(201);
    rig.provider
        .set(|c| Ok(Some(sched(c.id, &[(1, T0 + 100)]))));
    let after = rig.stale();
    assert!(after.skipped.is_none());
    assert_eq!(
        after.refreshed.len(),
        2,
        "show 1 waits for its own failure backoff"
    );
}

#[test]
fn losing_the_network_sets_a_one_hour_backoff() {
    let mut rig = Rig::new();
    rig.add("A", 1);
    rig.add("B", 2);
    rig.provider.set(|_| Err(Error::unreachable("no route")));
    let report = rig.stale();
    assert_eq!(report.backoff_until, Some(T0 + 3600));
    assert_eq!(rig.provider.call_ids(), vec![1]);
}

#[test]
fn an_ordinary_error_blocks_nobody_else() {
    let mut rig = Rig::new();
    rig.add("A", 1);
    rig.add("B", 2);
    rig.provider.set(|c| {
        if c.id == 1 {
            Err(Error::network("HTTP 503", true))
        } else {
            Ok(Some(sched(c.id, &[(1, T0 + 100)])))
        }
    });
    let report = rig.stale();
    assert_eq!((report.failed.len(), report.refreshed.len()), (1, 1));
    assert_eq!(report.backoff_until, None);
    assert_eq!(rig.store.meta_get(REFRESH_BACKOFF_KEY).unwrap(), None);
}

#[test]
fn a_stalled_request_ends_the_refresh_at_sixty_seconds() {
    let mut rig = Rig::new();
    let first = rig.add("A", 1);
    let second = rig.add("B", 2);
    let clock = rig.clock.clone();
    rig.provider.set(move |_| {
        clock.advance(70);
        Err(Error::Interrupted)
    });

    let report = rig.stale();

    assert_eq!(report.interrupted, Some(first));
    assert_eq!(
        rig.provider.call_ids(),
        vec![1],
        "no further show is started"
    );
    assert!(
        rig.provider.calls()[0].remaining <= REFRESH_BUDGET,
        "{:?}",
        rig.provider.calls()[0].remaining
    );
    let a = rig.show(first);
    assert_eq!(
        (a.schedule_failures, a.schedule_refreshed_at),
        (0, None),
        "an interruption is not a failure"
    );
    assert_eq!(
        a.schedule_attempted_at,
        Some(T0 + 70),
        "but it moves the show to the back"
    );
    assert_eq!(rig.show(second).schedule_attempted_at, None);
}

#[test]
fn the_refresh_runs_under_a_sixty_second_sub_deadline_of_the_tick() {
    let mut rig = Rig::new();
    rig.add("A", 1);
    ok_provider(&rig);
    rig.stale_with(240);
    assert_eq!(rig.provider.calls()[0].remaining, REFRESH_BUDGET);
    rig.provider.clear();
    rig.add("B", 2);
    rig.stale_with(45);
    assert_eq!(
        rig.provider.calls()[0].remaining,
        Duration::from_secs(45),
        "never longer than the tick has left"
    );
}

#[test]
fn nothing_starts_when_less_than_thirty_seconds_of_the_tick_remain() {
    let mut rig = Rig::new();
    rig.add("A", 1);
    ok_provider(&rig);
    let report = rig.stale_with(20);
    assert_eq!(report.skipped, Some(SkipReason::NotEnoughTime));
    assert!(rig.provider.calls().is_empty());
    assert_eq!(rig.show(1).schedule_attempted_at, None);
}

#[test]
fn no_further_show_starts_once_the_tick_is_nearly_spent() {
    let mut rig = Rig::new();
    for i in 1..=4 {
        rig.add(&format!("S{i}"), i);
    }
    let clock = rig.clock.clone();
    rig.provider.set(move |c| {
        clock.advance(35);
        Ok(Some(sched(c.id, &[(1, T0 + 100)])))
    });
    // 70 s of tick: the first call runs at 70 s left, the second at 35 s left, the third would start with 0 left.
    let report = rig.stale_with(70);
    assert_eq!(report.refreshed.len(), 2, "{report:?}");
    assert_eq!(rig.provider.call_ids(), vec![1, 2]);
    assert_eq!(rig.show(3).schedule_attempted_at, None);
}

#[test]
fn disabled_archived_and_fresh_shows_are_left_alone() {
    let mut rig = Rig::new();
    let on = rig.add("On", 1);
    let off = rig.add("Off", 2);
    let archived = rig.add("Archived", 3);
    let fresh = rig.add("Fresh", 4);
    rig.store.set_enabled(off, false).unwrap();
    let mut a = rig.show(archived);
    a.archived = true;
    rig.store.update_show(&a).unwrap();
    let mut f = rig.show(fresh);
    f.schedule_refreshed_at = Some(T0 - 3600);
    rig.store.update_show(&f).unwrap();
    ok_provider(&rig);

    let report = rig.stale();
    assert_eq!(report.refreshed, vec![on]);
    assert_eq!(rig.provider.call_ids(), vec![1]);
}

#[test]
fn a_show_refreshed_a_day_ago_is_stale_again() {
    let mut rig = Rig::new();
    let id = rig.add("A", 1);
    ok_provider(&rig);
    rig.stale();
    rig.provider.clear();
    rig.clock.advance(24 * 3600 - 1);
    assert!(rig.stale().refreshed.is_empty());
    rig.clock.advance(1);
    assert_eq!(rig.stale().refreshed, vec![id]);
}
