use super::*;
use crate::nyaa::feed::parse_feed;

fn rel(title: &str, seeders: u32, trusted: bool, n: u64, published: i64) -> Release {
    Release {
        title: title.into(),
        torrent_url: format!("https://nyaa.si/download/{n}.torrent"),
        view_url: format!("https://nyaa.si/view/{n}"),
        info_hash: format!("{n:040x}"),
        seeders,
        size_bytes: 1,
        trusted,
        published_at: published,
    }
}

fn simple(title: &str, n: u64) -> Release {
    rel(title, 10, false, n, 1_000)
}

fn target(titles: &[&str], episode: i32) -> Target {
    Target {
        titles: titles.iter().map(|t| t.to_string()).collect(),
        episode,
    }
}

fn prefs() -> Preferences {
    Preferences {
        resolution: "1080p".into(),
        ..Preferences::default()
    }
}

fn fixture_releases(name: &str) -> Vec<Release> {
    let xml = std::fs::read_to_string(format!(
        "{}/tests/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    parse_feed(&xml).unwrap()
}

fn sample() -> Vec<Release> {
    fixture_releases("nyaa_rss_sample.xml")
}

const SHOW: [&str; 3] = [
    "Tensei Shitara Ken Deshita 2nd Season",
    "Reincarnated as a Sword 2nd Season",
    "Tensei Shitara Ken Deshita",
];

fn picked(selection: &Selection) -> &Release {
    match &selection.outcome {
        Outcome::Found(pick) => &pick.release,
        other => panic!("expected Found, got {other:?}"),
    }
}

fn reason_of(selection: &Selection, title_start: &str) -> Rejection {
    selection
        .rejected
        .iter()
        .find(|(r, _)| r.title.starts_with(title_start))
        .unwrap_or_else(|| {
            panic!(
                "{title_start} was not rejected: {:?}",
                selection
                    .rejected
                    .iter()
                    .map(|(r, _)| &r.title)
                    .collect::<Vec<_>>()
            )
        })
        .1
        .clone()
}

// ---------------------------------------------------------------- similarity (D32 b)

#[test]
fn the_examples_of_d32_score_as_documented() {
    assert!((similarity("Naruto", "Naruto Shippuden") - 0.5).abs() < 1e-9);
    assert!((similarity("Frieren", "Sousou no Frieren") - 1.0 / 3.0).abs() < 1e-9);
    assert_eq!(similarity("Naruto", "Bleach"), 0.0);
    assert_eq!(similarity("", "Naruto"), 0.0);
    assert_eq!(similarity("!!!", "???"), 0.0);
}

#[test]
fn case_punctuation_articles_apostrophes_and_width_do_not_matter() {
    assert_eq!(
        similarity("Re:Zero kara Hajimeru", "re zero KARA hajimeru"),
        1.0
    );
    assert_eq!(similarity("Fate/stay night", "Fate stay night"), 1.0);
    assert_eq!(
        similarity(
            "The Returner's Magic Should Be Special",
            "A Returners Magic Should Be Special"
        ),
        1.0
    );
    assert_eq!(
        similarity("The Returner\u{2019}s Magic", "Returners Magic"),
        1.0
    );
    assert_eq!(similarity("Ｔｉｔｌｅ　Ｏｎｅ", "Title One"), 1.0);
    assert_eq!(similarity("An Ordinary Day", "Ordinary Day"), 1.0);
}

#[test]
fn season_markers_meet_in_one_token() {
    for other in [
        "Title S2",
        "Title s02",
        "Title Season 2",
        "Title 2nd Season",
        "Title season 02",
    ] {
        assert_eq!(similarity("Title 2nd Season", other), 1.0, "{other}");
    }
    assert_eq!(similarity("Overlord IV", "Overlord S4"), 1.0);
    assert_eq!(similarity("Overlord IV", "Overlord 4th Season"), 1.0);
    assert!(similarity("Title 2nd Season", "Title") < 1.0);
    assert!(similarity("Title 2nd Season", "Title 3rd Season") < 1.0);
}

#[test]
fn a_first_season_marker_is_dropped() {
    assert_eq!(similarity("Title S1", "Title"), 1.0);
    assert_eq!(similarity("Title 1st Season", "Title"), 1.0);
    assert_eq!(similarity("Title Season 1", "Title"), 1.0);
}

#[test]
fn normalise_returns_tokens_and_the_season() {
    let (tokens, season) = normalise("The Returner's Magic 2nd Season");
    assert_eq!(
        tokens.into_iter().collect::<Vec<_>>(),
        vec!["magic", "returners", "s2"]
    );
    assert_eq!(season, Some(2));
    assert_eq!(normalise("Plain Title").1, None);
    assert_eq!(normalise("Title I").1, None, "a lone I is not a season");
    assert_eq!(
        normalise("II").1,
        None,
        "a numeral that is the whole title is not a season"
    );
    assert_eq!(normalise("Title S1").1, Some(1));
}

// ---------------------------------------------------------------- the real feed

#[test]
fn the_real_feed_gives_the_first_listed_group_its_release() {
    let mut p = prefs();
    p.groups = vec!["Judas".into(), "ToonsHub".into()];
    p.groups_are_allow_list = true;
    let selection = select(&sample(), &target(&SHOW, 12), &p);

    let pick = picked(&selection);
    assert!(pick.title.starts_with("[Judas]"), "{}", pick.title);
    assert_eq!(
        selection.rejected.len(),
        9,
        "every other release has a reason"
    );

    assert_eq!(
        reason_of(&selection, "[Prejudice-Studio]"),
        Rejection::Batch
    );
    assert_eq!(reason_of(&selection, "[FoundYears]"), Rejection::Episode);
    assert_eq!(
        reason_of(&selection, "[SubsPlease]"),
        Rejection::GroupNotAllowed
    );
    assert_eq!(
        reason_of(&selection, "[Isekai]"),
        Rejection::GroupNotAllowed
    );
    assert_eq!(
        reason_of(&selection, "Reincarnated as a Sword S02E12"),
        Rejection::GroupNotAllowed
    );
}

#[test]
fn reordering_the_groups_changes_the_pick() {
    let mut p = prefs();
    p.groups = vec!["ToonsHub".into(), "Judas".into()];
    p.groups_are_allow_list = true;
    let selection = select(&sample(), &target(&SHOW, 12), &p);
    let pick = picked(&selection);
    assert!(pick.title.starts_with("[ToonsHub]"), "{}", pick.title);
    let toons_best = sample()
        .into_iter()
        .filter(|r| r.title.starts_with("[ToonsHub]") && r.title.contains("S02E12"))
        .map(|r| r.seeders)
        .max()
        .unwrap();
    assert_eq!(pick.seeders, toons_best, "the most seeded of that group");
}

#[test]
fn without_a_group_list_trust_then_seeders_decide() {
    let p = prefs();
    let selection = select(&sample(), &target(&SHOW, 12), &p);
    let pick = picked(&selection);
    assert!(pick.title.starts_with("[SubsPlease]"), "{}", pick.title);
    assert!(pick.trusted);
    let trusted_seeders: Vec<u32> = sample()
        .iter()
        .filter(|r| r.trusted)
        .map(|r| r.seeders)
        .collect();
    assert_eq!(pick.seeders, *trusted_seeders.iter().max().unwrap());
}

#[test]
fn a_single_allowed_group_is_the_only_one_considered() {
    let mut p = prefs();
    p.groups = vec!["Erai-raws".into()];
    p.groups_are_allow_list = true;
    let selection = select(&sample(), &target(&SHOW, 12), &p);
    assert!(picked(&selection).title.starts_with("[Erai-raws]"));
    let mut missing = prefs();
    missing.groups = vec!["NoSuchGroup".into()];
    missing.groups_are_allow_list = true;
    assert_eq!(
        select(&sample(), &target(&SHOW, 12), &missing).outcome,
        Outcome::NotFound
    );
}

#[test]
fn group_names_match_ignoring_case_and_a_group_in_the_list_ranks_first_even_without_allow_list() {
    let mut p = prefs();
    p.groups = vec!["judas".into()];
    p.groups_are_allow_list = false;
    let selection = select(&sample(), &target(&SHOW, 12), &p);
    assert!(
        picked(&selection).title.starts_with("[Judas]"),
        "the listed group wins the ranking"
    );
    assert!(
        selection
            .rejected
            .iter()
            .all(|(_, r)| *r != Rejection::GroupNotAllowed)
    );
}

#[test]
fn required_tags_filter_and_there_is_no_silent_downgrade() {
    let tags = fixture_releases("nyaa_rss_tags.xml");
    let ep12 = target(&["FX Senshi Kurumi-chan", "FX Fighter Kurumi-chan"], 12);

    let none = select(&tags, &ep12, &prefs());
    assert!(matches!(none.outcome, Outcome::Found(_)));

    let mut dual = prefs();
    dual.require_dual_audio = true;
    let found = select(&tags, &ep12, &dual);
    assert!(
        picked(&found).title.contains("Dual-Audio") || picked(&found).title.contains("Dual Audio"),
        "{}",
        picked(&found).title
    );
    assert_eq!(
        reason_of(&found, "[Erai-raws] FX"),
        Rejection::MissingDualAudio
    );

    let mut both = prefs();
    both.require_dual_audio = true;
    both.require_multi_subs = true;
    let found = select(&tags, &ep12, &both);
    let title = &picked(&found).title;
    assert!(title.contains("Dual") && title.contains("Multi"), "{title}");

    // Nothing of episode 9 has multi subs: NotFound, not a plain release.
    let ep9 = target(
        &[
            "Reincarnated As A Sword 2nd Season",
            "Tensei Shitara Ken Deshita 2nd Season",
        ],
        9,
    );
    let mut multi = prefs();
    multi.require_multi_subs = true;
    let missing = select(&tags, &ep9, &multi);
    assert_eq!(missing.outcome, Outcome::NotFound);
    assert_eq!(
        reason_of(&missing, "[Anime Time]"),
        Rejection::MissingMultiSubs
    );
}

#[test]
fn a_tag_required_with_default_groups_finds_other_groups_in_the_real_feed() {
    // ToonsHub's S02E12 ADN release carries Multi-Subs; Judas's carries Eng-Subs only.
    let mut p = prefs();
    p.groups = vec!["Judas".into(), "ToonsHub".into()];
    p.groups_are_allow_list = true;
    p.require_multi_subs = true;
    let selection = select(&sample(), &target(&SHOW, 12), &p);
    assert!(picked(&selection).title.starts_with("[ToonsHub]"));
    assert_eq!(
        reason_of(&selection, "[Judas]"),
        Rejection::MissingMultiSubs
    );

    let mut dual = prefs();
    dual.require_dual_audio = true;
    assert_eq!(
        select(&sample(), &target(&SHOW, 12), &dual).outcome,
        Outcome::NotFound
    );
    let ep9 = select(&sample(), &target(&SHOW, 9), &dual);
    assert!(picked(&ep9).title.contains("S02E09"));
}

#[test]
fn the_resolution_filter_rejects_other_and_missing_resolutions() {
    let mut p = prefs();
    p.resolution = "720p".into();
    let selection = select(&sample(), &target(&SHOW, 12), &p);
    assert_eq!(selection.outcome, Outcome::NotFound);
    assert!(
        selection
            .rejected
            .iter()
            .any(|(_, r)| *r == Rejection::Resolution)
    );

    let releases = vec![
        simple("[G] Show - 05 [720p]", 1),
        simple("[G] Show - 05 [1080P]", 2),
        simple("[G] Show - 05", 3),
    ];
    let mut p1080 = prefs();
    p1080.resolution = "1080p".into();
    let selection = select(&releases, &target(&["Show"], 5), &p1080);
    assert_eq!(picked(&selection).info_hash, format!("{:040x}", 2));
    assert_eq!(
        reason_of(&selection, "[G] Show - 05 [720p]"),
        Rejection::Resolution
    );
    assert_eq!(
        reason_of(&selection, "[G] Show - 05"),
        Rejection::Resolution
    );

    let any = Preferences::default();
    assert_eq!(
        select(&releases, &target(&["Show"], 5), &any)
            .rejected
            .len(),
        2,
        "an empty resolution accepts any"
    );
}

#[test]
fn excluded_terms_are_matched_ignoring_case() {
    let mut p = prefs();
    p.groups = vec!["Judas".into(), "ToonsHub".into()];
    p.exclude_terms = vec!["hevc".into(), "  ".into()];
    let selection = select(&sample(), &target(&SHOW, 12), &p);
    assert!(picked(&selection).title.starts_with("[ToonsHub]"));
    assert_eq!(
        reason_of(&selection, "[Judas]"),
        Rejection::ExcludedTerm("hevc".into())
    );
}

#[test]
fn a_trusted_only_preference_rejects_untrusted_uploaders() {
    let mut p = prefs();
    p.trusted_only = true;
    let selection = select(&sample(), &target(&SHOW, 12), &p);
    assert!(picked(&selection).trusted);
    assert_eq!(reason_of(&selection, "[Judas]"), Rejection::NotTrusted);
}

// ---------------------------------------------------------------- ranking (D10)

#[test]
fn a_higher_version_beats_more_seeders() {
    let releases = vec![
        rel("[G] Show - 05 [1080p]", 500, false, 1, 1_000),
        rel("[G] Show - 05v2 [1080p]", 3, false, 2, 1_000),
    ];
    let selection = select(&releases, &target(&["Show"], 5), &prefs());
    assert_eq!(picked(&selection).info_hash, format!("{:040x}", 2));
}

#[test]
fn the_ranking_order_is_group_then_trust_then_version_then_seeders_then_date_then_hash() {
    let mut p = prefs();
    p.groups = vec!["A".into(), "B".into()];
    let t = target(&["Show"], 1);
    let win = |releases: &[Release]| select(releases, &t, &p).outcome;
    let pick_of = |outcome: Outcome| match outcome {
        Outcome::Found(p) => p.release.info_hash,
        other => panic!("{other:?}"),
    };
    let h = |n: u64| format!("{n:040x}");

    // group beats trust
    assert_eq!(
        pick_of(win(&[
            rel("[B] Show - 01 [1080p]", 1, true, 1, 1),
            rel("[A] Show - 01 [1080p]", 1, false, 2, 1)
        ])),
        h(2)
    );
    // an unlisted group ranks after listed ones
    assert_eq!(
        pick_of(win(&[
            rel("[Z] Show - 01 [1080p]", 99, true, 1, 1),
            rel("[B] Show - 01 [1080p]", 1, false, 2, 1)
        ])),
        h(2)
    );
    // trust beats version
    assert_eq!(
        pick_of(win(&[
            rel("[A] Show - 01v2 [1080p]", 9, false, 1, 1),
            rel("[A] Show - 01 [1080p]", 1, true, 2, 1)
        ])),
        h(2)
    );
    // version beats seeders
    assert_eq!(
        pick_of(win(&[
            rel("[A] Show - 01 [1080p]", 99, false, 1, 1),
            rel("[A] Show - 01v2 [1080p]", 1, false, 2, 1)
        ])),
        h(2)
    );
    // seeders beat date
    assert_eq!(
        pick_of(win(&[
            rel("[A] Show - 01 [1080p]", 5, false, 1, 9_000),
            rel("[A] Show - 01 [1080p]", 6, false, 2, 1)
        ])),
        h(2)
    );
    // newer beats hash
    assert_eq!(
        pick_of(win(&[
            rel("[A] Show - 01 [1080p]", 5, false, 1, 1),
            rel("[A] Show - 01 [1080p]", 5, false, 2, 2)
        ])),
        h(2)
    );
    // the smallest hash decides the rest
    assert_eq!(
        pick_of(win(&[
            rel("[A] Show - 01 [1080p]", 5, false, 7, 1),
            rel("[A] Show - 01 [1080p]", 5, false, 3, 1)
        ])),
        h(3)
    );
}

#[test]
fn the_pick_never_depends_on_the_order_of_the_feed() {
    let releases = vec![
        rel("[A] Show - 01 [1080p]", 5, false, 4, 1),
        rel("[A] Show - 01 [1080p]", 5, false, 2, 1),
        rel("[A] Show - 01 [1080p]", 5, false, 3, 1),
        rel("[A] Show - 01 [1080p]", 5, false, 1, 1),
    ];
    let t = target(&["Show"], 1);
    let expected = select(&releases, &t, &prefs()).outcome;
    assert!(matches!(&expected, Outcome::Found(p) if p.release.info_hash == format!("{:040x}", 1)));
    // all 24 orders
    let mut order = [0usize, 1, 2, 3];
    let mut seen = 0;
    fn permute(k: usize, order: &mut [usize; 4], f: &mut dyn FnMut(&[usize; 4])) {
        if k == 4 {
            f(order);
            return;
        }
        for i in k..4 {
            order.swap(k, i);
            permute(k + 1, order, f);
            order.swap(k, i);
        }
    }
    permute(0, &mut order, &mut |o| {
        let shuffled: Vec<Release> = o.iter().map(|&i| releases[i].clone()).collect();
        assert_eq!(select(&shuffled, &t, &prefs()).outcome, expected);
        seen += 1;
    });
    assert_eq!(seen, 24);
}

#[test]
fn zero_seeder_releases_count_only_when_nothing_else_is_left() {
    let only_dead = vec![rel("[G] Show - 05 [1080p]", 0, false, 1, 1)];
    let selection = select(&only_dead, &target(&["Show"], 5), &prefs());
    assert_eq!(picked(&selection).info_hash, format!("{:040x}", 1));

    let mixed = vec![
        rel("[A] Show - 05 [1080p]", 0, true, 1, 1),
        rel("[B] Show - 05 [1080p]", 1, false, 2, 1),
    ];
    let mut p = prefs();
    p.groups = vec!["A".into(), "B".into()];
    let selection = select(&mixed, &target(&["Show"], 5), &p);
    assert_eq!(
        picked(&selection).info_hash,
        format!("{:040x}", 2),
        "a seeded release beats a better-ranked dead one"
    );
    assert_eq!(reason_of(&selection, "[A]"), Rejection::NoSeeders);
}

// ---------------------------------------------------------------- episodes, batches, wrong shows

#[test]
fn only_the_target_episode_is_selected_and_batches_are_never_picked() {
    let releases = vec![
        simple("[G] Show - 04 [1080p]", 1),
        simple("[G] Show - 05 [1080p]", 2),
        simple("[G] Show - 06 [1080p]", 3),
        simple("[G] Show [01-12] [1080p]", 4),
        simple("[G] Show Complete [1080p]", 5),
        simple("[G] Show S01 [1080p]", 6),
        simple("[G] Show (Movie) [1080p]", 7),
    ];
    let selection = select(&releases, &target(&["Show"], 5), &prefs());
    assert_eq!(picked(&selection).info_hash, format!("{:040x}", 2));
    assert_eq!(reason_of(&selection, "[G] Show - 04"), Rejection::Episode);
    assert_eq!(reason_of(&selection, "[G] Show [01-12]"), Rejection::Batch);
    assert_eq!(reason_of(&selection, "[G] Show Complete"), Rejection::Batch);
    assert_eq!(reason_of(&selection, "[G] Show S01"), Rejection::Batch);
    assert_eq!(
        reason_of(&selection, "[G] Show (Movie)"),
        Rejection::Episode
    );
    assert_eq!(selection.rejected.len(), 6);
}

#[test]
fn the_episode_offset_is_applied_to_the_target() {
    let releases = vec![
        simple("[G] Show - 12 [1080p]", 1),
        simple("[G] Show - 24 [1080p]", 2),
    ];
    // AniList episode 12 of a second cour that releases number from 13: release number = 12 + 12.
    let selection = select(&releases, &target(&["Show"], 24), &prefs());
    assert_eq!(picked(&selection).info_hash, format!("{:040x}", 2));
    let none = select(&releases, &target(&["Show"], 13), &prefs());
    assert_eq!(none.outcome, Outcome::NotFound);
}

#[test]
fn a_different_show_is_rejected_with_its_score() {
    let releases = vec![
        simple("[G] Naruto Shippuden - 05 [1080p]", 1),
        simple("[G] Another Show Entirely - 05 [1080p]", 2),
    ];
    let selection = select(&releases, &target(&["Naruto"], 5), &prefs());
    assert_eq!(selection.outcome, Outcome::NotFound);
    match reason_of(&selection, "[G] Naruto") {
        Rejection::WrongShow { score } => assert!((score - 0.5).abs() < 1e-9),
        other => panic!("{other:?}"),
    }
    assert!(
        matches!(reason_of(&selection, "[G] Another"), Rejection::WrongShow { score } if score == 0.0)
    );
}

#[test]
fn aliases_rescue_a_release_that_uses_another_name() {
    let releases = vec![simple("[G] Frieren - 05 [1080p]", 1)];
    let only_primary = select(&releases, &target(&["Sousou no Frieren"], 5), &prefs());
    assert_eq!(only_primary.outcome, Outcome::NotFound);
    let with_alias = select(
        &releases,
        &target(&["Sousou no Frieren", "Frieren"], 5),
        &prefs(),
    );
    assert_eq!(picked(&with_alias).info_hash, format!("{:040x}", 1));
}

#[test]
fn a_name_given_in_parentheses_or_after_a_bar_is_matched_too() {
    let releases = vec![
        simple("[G] Romaji Name (English Name) - 05 [1080p]", 1),
        simple("[H] Other Words - 05 [1080p] | English Name", 2),
    ];
    let selection = select(&releases, &target(&["English Name"], 5), &prefs());
    let pick = picked(&selection);
    assert!(pick.title.starts_with("[G]") || pick.title.starts_with("[H]"));
    assert!(
        selection
            .rejected
            .iter()
            .all(|(_, r)| *r == Rejection::Outranked),
        "both name the tracked show: {:?}",
        selection.rejected
    );
}

#[test]
fn nothing_to_select_from_is_not_found() {
    assert_eq!(
        select(&[], &target(&["Show"], 1), &prefs()).outcome,
        Outcome::NotFound
    );
    assert_eq!(
        select(&sample(), &target(&[], 12), &prefs()).outcome,
        Outcome::NotFound
    );
    assert_eq!(
        select(&sample(), &target(&["!!!"], 12), &prefs()).outcome,
        Outcome::NotFound
    );
}

// ---------------------------------------------------------------- seasons and uncertainty (D32 c)

#[test]
fn the_right_season_is_found_next_to_another_season() {
    let releases = vec![
        simple("[G] Alpha Beta Gamma S01E12 [1080p]", 1),
        simple("[G] Alpha Beta Gamma S02E12 [1080p]", 2),
    ];
    let selection = select(
        &releases,
        &target(&["Alpha Beta Gamma 2nd Season"], 12),
        &prefs(),
    );
    assert_eq!(picked(&selection).info_hash, format!("{:040x}", 2));
    assert_eq!(
        reason_of(&selection, "[G] Alpha Beta Gamma S01E12"),
        Rejection::OtherSeason
    );

    let first = select(&releases, &target(&["Alpha Beta Gamma"], 12), &prefs());
    assert_eq!(
        picked(&first).info_hash,
        format!("{:040x}", 1),
        "no marker and season 1 are the same"
    );
    assert_eq!(
        reason_of(&first, "[G] Alpha Beta Gamma S02E12"),
        Rejection::OtherSeason
    );
}

#[test]
fn s02e05_counts_as_season_two() {
    let releases = vec![simple("[G] Alpha Beta Gamma S02E05 [1080p]", 1)];
    for title in [
        "Alpha Beta Gamma S2",
        "Alpha Beta Gamma 2nd Season",
        "Alpha Beta Gamma Season 2",
    ] {
        let selection = select(&releases, &target(&[title], 5), &prefs());
        assert_eq!(
            picked(&selection).info_hash,
            format!("{:040x}", 1),
            "{title}"
        );
    }
    let wrong = select(&releases, &target(&["Alpha Beta Gamma S3"], 5), &prefs());
    assert!(
        matches!(wrong.outcome, Outcome::Uncertain { .. }),
        "{:?}",
        wrong.outcome
    );
}

#[test]
fn it_is_uncertain_only_when_no_candidate_carries_the_wanted_season() {
    let only_first = vec![
        simple("[G] Alpha Beta Gamma S01E12 [1080p]", 1),
        simple("[H] Alpha Beta Gamma - 12 [1080p]", 2),
    ];
    let selection = select(
        &only_first,
        &target(&["Alpha Beta Gamma 2nd Season"], 12),
        &prefs(),
    );
    match &selection.outcome {
        Outcome::Uncertain { reason, candidates } => {
            assert!(reason.contains("another season"), "{reason}");
            assert_eq!(candidates.len(), 2);
            assert!(candidates.iter().all(|c| c.score >= MIN_SIMILARITY));
            assert!(
                candidates[0].link.ends_with(".torrent") && candidates[0].info_hash.len() == 40
            );
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        selection.rejected.len(),
        2,
        "they are still listed for the preview"
    );

    // A release of the wanted season makes the result certain again.
    let mut with_wanted = only_first.clone();
    with_wanted.push(simple("[I] Alpha Beta Gamma S02E12 [1080p]", 3));
    let selection = select(
        &with_wanted,
        &target(&["Alpha Beta Gamma 2nd Season"], 12),
        &prefs(),
    );
    assert_eq!(picked(&selection).info_hash, format!("{:040x}", 3));

    // No other-season release at all: simply not found.
    assert_eq!(
        select(&[], &target(&["Alpha Beta Gamma 2nd Season"], 12), &prefs()).outcome,
        Outcome::NotFound
    );
}

#[test]
fn a_release_of_the_wanted_season_that_fails_another_filter_is_not_uncertain() {
    // The S2 release exists but has the wrong resolution: nothing qualifies, and it is NotFound, not Uncertain.
    let releases = vec![
        simple("[G] Alpha Beta Gamma S01E12 [1080p]", 1),
        simple("[G] Alpha Beta Gamma S02E12 [720p]", 2),
    ];
    let selection = select(
        &releases,
        &target(&["Alpha Beta Gamma 2nd Season"], 12),
        &prefs(),
    );
    assert_eq!(selection.outcome, Outcome::NotFound);
    assert_eq!(
        reason_of(&selection, "[G] Alpha Beta Gamma S02E12"),
        Rejection::Resolution
    );
}

#[test]
fn a_borderline_similarity_is_uncertain_and_keeps_its_candidates() {
    let releases = vec![simple("[G] Alpha Beta - 05 [1080p]", 1)];
    let selection = select(&releases, &target(&["Alpha Beta Gamma"], 5), &prefs());
    match &selection.outcome {
        Outcome::Uncertain { reason, candidates } => {
            assert!(reason.contains("67%"), "{reason}");
            assert_eq!(candidates.len(), 1);
            assert!((candidates[0].score - 2.0 / 3.0).abs() < 1e-9);
        }
        other => panic!("{other:?}"),
    }
    assert!(selection.rejected.is_empty());
}

#[test]
fn an_uncertain_result_lists_at_most_five_candidates_best_ranked_first() {
    let releases: Vec<Release> = (1..=7)
        .map(|n| rel("[G] Alpha Beta - 05 [1080p]", 10 + n as u32, false, n, 1))
        .collect();
    let selection = select(&releases, &target(&["Alpha Beta Gamma"], 5), &prefs());
    match &selection.outcome {
        Outcome::Uncertain { candidates, .. } => {
            assert_eq!(candidates.len(), MAX_CANDIDATES);
            assert_eq!(
                candidates[0].info_hash,
                format!("{:040x}", 7),
                "most seeders first"
            );
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_confidence_line_is_at_three_quarters_and_the_match_line_at_three_fifths() {
    let release = vec![simple("[G] Alpha Beta Gamma - 05 [1080p]", 1)];
    // 3 of 4 tokens: exactly 0.75 is confident.
    let at_line = select(&release, &target(&["Alpha Beta Gamma Delta"], 5), &prefs());
    assert!(
        matches!(&at_line.outcome, Outcome::Found(p) if (p.score - 0.75).abs() < 1e-9),
        "{:?}",
        at_line.outcome
    );
    // 3 of 5 tokens: 0.6 matches but is not confident.
    let below = select(
        &release,
        &target(&["Alpha Beta Gamma Delta Epsilon"], 5),
        &prefs(),
    );
    assert!(
        matches!(below.outcome, Outcome::Uncertain { .. }),
        "{:?}",
        below.outcome
    );
    // 3 of 6 tokens: 0.5 is a different show.
    let different = select(
        &release,
        &target(&["Alpha Beta Gamma Delta Epsilon Zeta"], 5),
        &prefs(),
    );
    assert_eq!(different.outcome, Outcome::NotFound);
    assert!(matches!(
        different.rejected[0].1,
        Rejection::WrongShow { .. }
    ));
    let exact = select(&release, &target(&["Alpha Beta Gamma"], 5), &prefs());
    assert!(matches!(&exact.outcome, Outcome::Found(p) if p.score == 1.0));
}
#[test]
fn every_rejection_has_words_for_the_preview() {
    assert_eq!(Rejection::Batch.describe(), "batch");
    assert_eq!(Rejection::Resolution.describe(), "wrong resolution");
    assert_eq!(Rejection::MissingDualAudio.describe(), "no dual-audio tag");
    assert_eq!(Rejection::MissingMultiSubs.describe(), "no multi-subs tag");
    assert_eq!(Rejection::OtherSeason.describe(), "other season");
    assert_eq!(Rejection::Episode.describe(), "wrong episode");
    assert!(
        Rejection::WrongShow { score: 0.333 }
            .describe()
            .contains("0.33")
    );
    assert!(
        Rejection::ExcludedTerm("raw".into())
            .describe()
            .contains("\"raw\"")
    );
    assert!(Rejection::GroupNotAllowed.describe().contains("group"));
    assert!(Rejection::NotTrusted.describe().contains("trusted"));
    assert!(Rejection::NoSeeders.describe().contains("seeders"));
}

#[test]
fn no_release_is_both_picked_and_rejected_and_none_is_lost() {
    let mut p = prefs();
    p.groups = vec!["Judas".into(), "ToonsHub".into()];
    p.groups_are_allow_list = true;
    let releases = sample();
    let selection = select(&releases, &target(&SHOW, 12), &p);
    let pick = picked(&selection);
    assert!(
        selection
            .rejected
            .iter()
            .all(|(r, _)| r.info_hash != pick.info_hash)
    );
    // The pick is the only one that is not rejected for this setup.
    assert_eq!(selection.rejected.len() + 1, releases.len());
}
