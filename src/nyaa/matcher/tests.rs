use proptest::prelude::*;

use super::*;

struct Want {
    group: Option<&'static str>,
    show: &'static str,
    alts: &'static [&'static str],
    season: Option<u32>,
    episode: Option<u32>,
    version: u32,
    res: Option<&'static str>,
    batch: bool,
    dual: bool,
    multi: bool,
}

fn want(show: &'static str) -> Want {
    Want {
        group: None,
        show,
        alts: &[],
        season: None,
        episode: None,
        version: 1,
        res: None,
        batch: false,
        dual: false,
        multi: false,
    }
}

fn check(title: &str, w: Want) {
    let got = parse_title(title);
    let alts: Vec<&str> = got.alt_names.iter().map(String::as_str).collect();
    assert_eq!(got.group.as_deref(), w.group, "group of {title:?}");
    assert_eq!(got.show_text, w.show, "show_text of {title:?}");
    assert_eq!(alts, w.alts, "alt_names of {title:?}");
    assert_eq!(got.season, w.season, "season of {title:?}");
    assert_eq!(got.episode, w.episode, "episode of {title:?}");
    assert_eq!(got.version, w.version, "version of {title:?}");
    assert_eq!(got.resolution.as_deref(), w.res, "resolution of {title:?}");
    assert_eq!(got.is_batch, w.batch, "is_batch of {title:?}");
    assert_eq!(got.dual_audio, w.dual, "dual_audio of {title:?}");
    assert_eq!(got.multi_subs, w.multi, "multi_subs of {title:?}");
}

// ---------------------------------------------------------------- every real title of the fixtures

#[test]
fn the_ten_real_releases_of_the_sample_feed() {
    check(
        "[Prejudice-Studio] 转生就是剑 第二季 Tensei Shitara Ken Deshita S2 [01-12][B-Intl WEB-DL 1080P AVC 8Bit AAC MKV][简繁内封]",
        Want {
            group: Some("Prejudice-Studio"),
            season: Some(2),
            res: Some("1080p"),
            batch: true,
            ..want("转生就是剑 第二季 Tensei Shitara Ken Deshita")
        },
    );
    check(
        "[Isekai] Tensei Shitara Ken Deshita Season 2 - 12 (ADN WEB-DL 1080p AVC AAC) [D4FB94C9]",
        Want {
            group: Some("Isekai"),
            season: Some(2),
            episode: Some(12),
            res: Some("1080p"),
            ..want("Tensei Shitara Ken Deshita")
        },
    );
    check(
        "[ToonsHub] Reincarnated as a Sword S02E09 1080p HIDIVE WEB-DL DUAL AAC2.0 H.264 (Tensei Shitara Ken Deshita, Dual-Audio, English-Sub)",
        Want {
            group: Some("ToonsHub"),
            alts: &["Tensei Shitara Ken Deshita"],
            season: Some(2),
            episode: Some(9),
            res: Some("1080p"),
            dual: true,
            ..want("Reincarnated as a Sword")
        },
    );
    check(
        "[Judas] Tensei shitara Ken deshita (Reincarnated as a Sword) - S02E12 [1080p][HEVC x265 10bit][Eng-Subs] (Weekly)",
        Want {
            group: Some("Judas"),
            alts: &["Reincarnated as a Sword"],
            season: Some(2),
            episode: Some(12),
            res: Some("1080p"),
            ..want("Tensei shitara Ken deshita")
        },
    );
    check(
        "[ToonsHub] Reincarnated as a Sword S02E12 1080p ADN WEB-DL AAC2.0 H.264 (Tensei Shitara Ken Deshita, Multi-Subs)",
        Want {
            group: Some("ToonsHub"),
            alts: &["Tensei Shitara Ken Deshita"],
            season: Some(2),
            episode: Some(12),
            res: Some("1080p"),
            multi: true,
            ..want("Reincarnated as a Sword")
        },
    );
    check(
        "Reincarnated as a Sword S02E12 Reincarnated as a Sword 12 1080p ADN WEB-DL AAC2.0 H.264-VARYG (Tensei Shitara Ken Deshita 2nd Season, Multi-Subs)",
        Want {
            group: Some("VARYG"),
            alts: &["Tensei Shitara Ken Deshita"],
            season: Some(2),
            episode: Some(12),
            res: Some("1080p"),
            multi: true,
            ..want("Reincarnated as a Sword")
        },
    );
    check(
        "[SubsPlease] Tensei Shitara Ken Deshita S2 - 12 (1080p) [23776389].mkv",
        Want {
            group: Some("SubsPlease"),
            season: Some(2),
            episode: Some(12),
            res: Some("1080p"),
            ..want("Tensei Shitara Ken Deshita")
        },
    );
    check(
        "[Erai-raws] Tensei Shitara Ken Deshita II - 12 [1080p HIDIVE WEB-DL AVC AAC][589AAD42]",
        Want {
            group: Some("Erai-raws"),
            season: Some(2),
            episode: Some(12),
            res: Some("1080p"),
            ..want("Tensei Shitara Ken Deshita")
        },
    );
    check(
        "[ToonsHub] Reincarnated as a Sword S02E12 1080p HIDIVE WEB-DL AAC2.0 H.264 (Tensei Shitara Ken Deshita, English-Sub)",
        Want {
            group: Some("ToonsHub"),
            alts: &["Tensei Shitara Ken Deshita"],
            season: Some(2),
            episode: Some(12),
            res: Some("1080p"),
            ..want("Reincarnated as a Sword")
        },
    );
    check(
        "[FoundYears] Reincarnated as a Sword - S02E08 (ADN WEB-DL 1080p AVC AAC) [Dual-Audio] | Tensei Shitara Ken Deshita",
        Want {
            group: Some("FoundYears"),
            alts: &["Tensei Shitara Ken Deshita"],
            season: Some(2),
            episode: Some(8),
            res: Some("1080p"),
            dual: true,
            ..want("Reincarnated as a Sword")
        },
    );
}

#[test]
fn the_eight_real_tagged_releases() {
    check(
        "[Judas] FX Senshi Kurumi-chan (FX Fighter Kurumi-chan) - S01E12 [1080p][HEVC x265 10bit][Dual-Audio][Multi-Subs] (Weekly)",
        Want {
            group: Some("Judas"),
            alts: &["FX Fighter Kurumi-chan"],
            season: Some(1),
            episode: Some(12),
            res: Some("1080p"),
            dual: true,
            multi: true,
            ..want("FX Senshi Kurumi-chan")
        },
    );
    check(
        "[Anime Time] Reincarnated As A Sword - S02E09 [1080p][HEVC 10bit x265][AAC][Dual-Audio] [ENG Sub] [Weekly]",
        Want {
            group: Some("Anime Time"),
            season: Some(2),
            episode: Some(9),
            res: Some("1080p"),
            dual: true,
            ..want("Reincarnated As A Sword")
        },
    );
    check(
        "[Trix] FX Fighter Kurumi-chan S01E12 [WEBRip 1080p AV1 Opus] (Dual Audio, Multi Subs, VOSTFR) | FX Senshi Kurumi chan (Weekly)",
        Want {
            group: Some("Trix"),
            alts: &["FX Senshi Kurumi chan"],
            season: Some(1),
            episode: Some(12),
            res: Some("1080p"),
            dual: true,
            multi: true,
            ..want("FX Fighter Kurumi-chan")
        },
    );
    check(
        "[ToonsHub] FX Fighter Kurumi-chan S01E12 1080p CR WEB-DL DUAL AAC2.0 H.264 (FX Senshi Kurumi-chan, Dual-Audio, Multi-Subs)",
        Want {
            group: Some("ToonsHub"),
            alts: &["FX Senshi Kurumi-chan"],
            season: Some(1),
            episode: Some(12),
            res: Some("1080p"),
            dual: true,
            multi: true,
            ..want("FX Fighter Kurumi-chan")
        },
    );
    check(
        "[ToonsHub] GuAn S01E22 1080p VIKI WEB-DL AAC2.0 H.264 (Yi Zhan Cangqiong, Multi-Subs)",
        Want {
            group: Some("ToonsHub"),
            alts: &["Yi Zhan Cangqiong"],
            season: Some(1),
            episode: Some(22),
            res: Some("1080p"),
            multi: true,
            ..want("GuAn")
        },
    );
    check(
        "[Erai-raws] FX Senshi Kurumi-chan - 12 [1080p CR WEB-DL AVC AAC][MultiSub][7AB0D408]",
        Want {
            group: Some("Erai-raws"),
            episode: Some(12),
            res: Some("1080p"),
            multi: true,
            ..want("FX Senshi Kurumi-chan")
        },
    );
    check(
        "[Erai-raws] Kikansha no Mahou wa Tokubetsu desu 2nd Season - 11 [1080p CR WEBRip HEVC AAC][MultiSub][77FF4335]",
        Want {
            group: Some("Erai-raws"),
            season: Some(2),
            episode: Some(11),
            res: Some("1080p"),
            multi: true,
            ..want("Kikansha no Mahou wa Tokubetsu desu")
        },
    );
    check(
        "[ToonsHub] Classroom of the Elite S04E16 1080p CR WEB-DL MULTi DDP2.0 H.264 (Youkoso Jitsuryoku Shijou Shugi no Kyoushitsu e, Multi-Audio, Multi-Subs)",
        Want {
            group: Some("ToonsHub"),
            alts: &["Youkoso Jitsuryoku Shijou Shugi no Kyoushitsu e"],
            season: Some(4),
            episode: Some(16),
            res: Some("1080p"),
            multi: true,
            ..want("Classroom of the Elite")
        },
    );
}

#[test]
fn every_title_of_both_fixtures_parses_with_a_name_and_an_episode_or_batch_flag() {
    for file in ["nyaa_rss_sample.xml", "nyaa_rss_tags.xml"] {
        let xml = std::fs::read_to_string(format!(
            "{}/tests/fixtures/{file}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        for release in crate::nyaa::feed::parse_feed(&xml).unwrap() {
            let parsed = parse_title(&release.title);
            assert!(!parsed.show_text.is_empty(), "{}", release.title);
            assert!(
                parsed.episode.is_some() || parsed.is_batch,
                "neither an episode nor a batch: {}",
                release.title
            );
            assert_eq!(
                parsed.resolution.as_deref(),
                Some("1080p"),
                "{}",
                release.title
            );
        }
    }
}

// ---------------------------------------------------------------- the common patterns

#[test]
fn the_classic_layout() {
    check(
        "[SubsPlease] Sousou no Frieren - 05 (1080p) [ABCDEF12].mkv",
        Want {
            group: Some("SubsPlease"),
            episode: Some(5),
            res: Some("1080p"),
            ..want("Sousou no Frieren")
        },
    );
}

#[test]
fn versions() {
    check(
        "[Group] Title - 05v2 [720p]",
        Want {
            group: Some("Group"),
            episode: Some(5),
            version: 2,
            res: Some("720p"),
            ..want("Title")
        },
    );
    check(
        "[Group] Title - 05 v3 (1080p)",
        Want {
            group: Some("Group"),
            episode: Some(5),
            version: 3,
            res: Some("1080p"),
            ..want("Title")
        },
    );
    check(
        "[Group] Title S01E05v2 [1080p]",
        Want {
            group: Some("Group"),
            season: Some(1),
            episode: Some(5),
            version: 2,
            res: Some("1080p"),
            ..want("Title")
        },
    );
    check(
        "[Judas] X - S02E12 [1080p][Dual-Audio][Multi-Subs]v2 (Weekly)",
        Want {
            group: Some("Judas"),
            season: Some(2),
            episode: Some(12),
            version: 2,
            res: Some("1080p"),
            dual: true,
            multi: true,
            ..want("X")
        },
    );
}

#[test]
fn episode_forms() {
    for (title, episode, season) in [
        ("[G] Title E05 [1080p]", 5, None),
        ("[G] Title EP05 [1080p]", 5, None),
        ("[G] Title Ep. 5 [1080p]", 5, None),
        ("[G] Title Episode 5 [1080p]", 5, None),
        ("[G] Title S1E5 [1080p]", 5, Some(1)),
        ("[G] Title S01E05 [1080p]", 5, Some(1)),
        ("[G] Title s02e05 [1080p]", 5, Some(2)),
        ("[G] Title S02 E05 [1080p]", 5, Some(2)),
        ("[G] Title - 1000 [1080p]", 1000, None),
        ("[G] Title - 5 [1080p]", 5, None),
        ("[G] Title 12 1080p WEB-DL", 12, None),
    ] {
        let got = parse_title(title);
        assert_eq!(got.episode, Some(episode), "{title}");
        assert_eq!(got.season, season, "{title}");
        assert!(!got.is_batch, "{title}");
        assert_eq!(got.show_text, "Title", "{title}");
    }
}

#[test]
fn season_markers_come_off_the_name() {
    for (title, season) in [
        ("[G] Title 2nd Season - 03 [1080p]", 2),
        ("[G] Title 3rd Season - 03 [1080p]", 3),
        ("[G] Title 4th Season - 03 [1080p]", 4),
        ("[G] Title Season 3 - 03 [1080p]", 3),
        ("[G] Title S3 - 03 [1080p]", 3),
        ("[G] Title S03 - 03 [1080p]", 3),
        ("[G] Title III - 03 [1080p]", 3),
        ("[G] Title IV - 03 [1080p]", 4),
    ] {
        let got = parse_title(title);
        assert_eq!(got.season, Some(season), "{title}");
        assert_eq!(got.show_text, "Title", "{title}");
        assert_eq!(got.episode, Some(3), "{title}");
    }
    check(
        "[G] Mob Psycho 100 II - 05 [1080p]",
        Want {
            group: Some("G"),
            season: Some(2),
            episode: Some(5),
            res: Some("1080p"),
            ..want("Mob Psycho 100")
        },
    );
}

#[test]
fn a_roman_numeral_is_a_season_after_a_name_but_not_when_it_is_the_whole_name() {
    check(
        "[G] Overlord IV - 05 [1080p]",
        Want {
            group: Some("G"),
            season: Some(4),
            episode: Some(5),
            res: Some("1080p"),
            ..want("Overlord")
        },
    );
    check(
        "[G] II - 05 [1080p]",
        Want {
            group: Some("G"),
            episode: Some(5),
            res: Some("1080p"),
            ..want("II")
        },
    );
    check(
        "[G] Title - 05 [1080p]",
        Want {
            group: Some("G"),
            episode: Some(5),
            res: Some("1080p"),
            ..want("Title")
        },
    );
    let lower = parse_title("[G] Title ii - 05 [1080p]");
    assert_eq!(lower.season, None, "only upper-case numerals count");
}
#[test]
fn numbers_in_the_name_are_not_episodes() {
    check(
        "[G] Mob Psycho 100 - 05 [1080p]",
        Want {
            group: Some("G"),
            episode: Some(5),
            res: Some("1080p"),
            ..want("Mob Psycho 100")
        },
    );
    check(
        "[G] 86 - Eighty Six - 05 [1080p]",
        Want {
            group: Some("G"),
            episode: Some(5),
            res: Some("1080p"),
            ..want("86 - Eighty Six")
        },
    );
    check(
        "[G] Title (2019) - 05 [1080p][HEVC 10bit x265]",
        Want {
            group: Some("G"),
            episode: Some(5),
            res: Some("1080p"),
            ..want("Title")
        },
    );
    let film = parse_title("[G] Title (2019) [1080p]");
    assert_eq!(
        (film.episode, film.is_batch, film.show_text.as_str()),
        (None, false, "Title")
    );
}

#[test]
fn ranges_batches_and_season_packs() {
    for title in [
        "[G] Title [01-12] [1080p]",
        "[G] Title (01~24) BD 1080p",
        "[G] Title - 01-12 [1080p]",
        "[G] Title S02E01-E12 [1080p]",
        "[G] Title Batch [1080p]",
        "[G] Title Complete Series [1080p]",
        "[G] Title BD Box Set [1080p]",
        "[G] Title S01 [1080p]",
        "[G] Title 2nd Season [1080p]",
        "Fate Zero S01 BluRay 1080p FLAC 2.0 AVC REMUX -FraMeSToR (Fate/Zero)",
    ] {
        let got = parse_title(title);
        assert!(got.is_batch, "{title}");
        assert_eq!(got.episode, None, "{title}");
    }
}

#[test]
fn a_year_range_is_not_an_episode_range() {
    let got = parse_title("[G] Title (2010-2011) [1080p]");
    assert!(!got.is_batch);
    assert_eq!(got.episode, None);
}

#[test]
fn a_title_without_a_marker_is_a_film_not_a_batch() {
    check(
        "[G] Title Movie [1080p]",
        Want {
            group: Some("G"),
            res: Some("1080p"),
            ..want("Title Movie")
        },
    );
    check(
        "[G] Title [1080p]",
        Want {
            group: Some("G"),
            res: Some("1080p"),
            ..want("Title")
        },
    );
}

#[test]
fn a_group_after_a_codec_is_found_when_there_is_no_bracketed_group() {
    check(
        "Some.Show.S02E05.1080p.WEB.H264-GRP",
        Want {
            group: Some("GRP"),
            season: Some(2),
            episode: Some(5),
            res: Some("1080p"),
            ..want("Some Show")
        },
    );
    check(
        "Title - 05 [1080p]",
        Want {
            episode: Some(5),
            res: Some("1080p"),
            ..want("Title")
        },
    );
    let hyphenated = parse_title("Re-Zero kara Hajimeru Isekai Seikatsu S03E05 1080p");
    assert_eq!(
        hyphenated.group, None,
        "a hyphen inside a name is not a group"
    );
    assert_eq!(
        hyphenated.show_text,
        "Re-Zero kara Hajimeru Isekai Seikatsu"
    );
}

#[test]
fn resolutions() {
    assert_eq!(
        parse_title("[G] T - 05 [1080P]").resolution.as_deref(),
        Some("1080p")
    );
    assert_eq!(
        parse_title("[G] T - 05 [720p]").resolution.as_deref(),
        Some("720p")
    );
    assert_eq!(
        parse_title("[G] T - 05 [2160p]").resolution.as_deref(),
        Some("2160p")
    );
    assert_eq!(
        parse_title("[G] T - 05 [1920x1080]").resolution.as_deref(),
        Some("1080p")
    );
    assert_eq!(
        parse_title("[G] T - 05 [4K]").resolution.as_deref(),
        Some("2160p")
    );
    assert_eq!(parse_title("[G] T - 05").resolution, None);
    assert_eq!(
        parse_title("[G] T - 05 [x265 10bit AAC2.0]").resolution,
        None
    );
}

// ---------------------------------------------------------------- tags (D30)

#[test]
fn every_dual_audio_spelling_counts_when_it_is_a_tag() {
    for tag in [
        "[Dual Audio]",
        "[Dual-Audio]",
        "[DualAudio]",
        "[Dual_Audio]",
        "(Dual Audio)",
        "[dual-audio]",
        "[DUAL AUDIO]",
    ] {
        let got = parse_title(&format!("[G] Title - 05 [1080p] {tag}"));
        assert!(got.dual_audio, "{tag}");
        assert!(!got.multi_subs, "{tag}");
    }
}

#[test]
fn every_multi_subs_spelling_counts_when_it_is_a_tag() {
    for tag in [
        "[Multi-Subs]",
        "[Multi Subs]",
        "[MultiSub]",
        "[MultiSubs]",
        "(Multiple Subtitles)",
        "[Multiple Subtitle]",
        "[multi_subs]",
        "[Multi-Sub]",
    ] {
        let got = parse_title(&format!("[G] Title - 05 [1080p] {tag}"));
        assert!(got.multi_subs, "{tag}");
        assert!(!got.dual_audio, "{tag}");
    }
}

#[test]
fn a_tag_in_a_list_counts_but_look_alikes_do_not() {
    assert!(parse_title("[G] T - 05 (FX, Dual Audio, Multi Subs, VOSTFR)").dual_audio);
    assert!(parse_title("[G] T - 05 (FX, Dual Audio, Multi Subs, VOSTFR)").multi_subs);
    for title in [
        "[G] T - 05 [Eng-Subs]",
        "[G] T - 05 [ENG Sub]",
        "[G] T - 05 (English-Sub)",
        "[G] T - 05 [Multi-Audio]",
        "[G] T - 05 DUAL AAC2.0 MULTi",
        "[G] T - 05 [Dual]",
        "[G] T - 05 [Subs]",
    ] {
        let got = parse_title(title);
        assert!(!got.dual_audio && !got.multi_subs, "{title}: {got:?}");
    }
}

#[test]
fn a_tag_word_after_the_marker_counts_even_without_brackets() {
    assert!(parse_title("[G] Title - 05 1080p Dual Audio").dual_audio);
    assert!(parse_title("[G] Title - 05 1080p Multi Subs").multi_subs);
}

#[test]
fn a_tag_inside_the_show_name_does_not_count() {
    let a = parse_title("[G] Dual Audio Detective - 05 [1080p]");
    assert!(!a.dual_audio, "{a:?}");
    assert_eq!(a.show_text, "Dual Audio Detective");
    let b = parse_title("[G] Multi Subs Academy - 05 [1080p]");
    assert!(!b.multi_subs, "{b:?}");
    let c = parse_title("[G] Dual-Audio Hero S01E05 1080p WEB-DL");
    assert!(!c.dual_audio, "{c:?}");
    let d = parse_title("[G] Dual Audio Hero (Dual Audio Hero) - 05 [Dual Audio]");
    assert!(d.dual_audio, "the bracketed tag still counts: {d:?}");
    let e = parse_title("[Dual-Audio Fans] Title - 05 [1080p]");
    assert!(!e.dual_audio, "a group name is not a tag: {e:?}");
}

// ---------------------------------------------------------------- odd input

#[test]
fn degenerate_titles_give_empty_results_not_panics() {
    for title in [
        "", "   ", "[]", "[Group]", "[Group] ", "()", "- 05", "S", "[[[", "]]]", "((( ", "|", "|||",
    ] {
        let got = parse_title(title);
        assert!(got.version >= 1, "{title:?}");
        let _ = got;
    }
    let empty = parse_title("");
    assert_eq!(
        (empty.show_text.as_str(), empty.episode, empty.group.clone()),
        ("", None, None)
    );
    assert_eq!(parse_title("[Group]").group.as_deref(), Some("Group"));
}

#[test]
fn non_latin_titles_and_odd_unicode_survive() {
    check(
        "[组] 标题 - 05 [1080p]",
        Want {
            group: Some("组"),
            episode: Some(5),
            res: Some("1080p"),
            ..want("标题")
        },
    );
    let wide = parse_title("【组】标题　第5话");
    assert!(!wide.show_text.is_empty());
    let emoji = parse_title("[G] Title 🎌 - 05 [1080p] 🎉");
    assert_eq!(emoji.episode, Some(5));
}

#[test]
fn a_very_long_title_is_handled() {
    let long = format!("[G] {} - 05 [1080p]", "Word ".repeat(2_000));
    let got = parse_title(&long);
    assert_eq!(got.episode, Some(5));
}

#[test]
fn parenthesised_alt_names_and_bar_names_are_collected_without_tags_or_tech() {
    let got = parse_title(
        "[G] Name One (Name Two) | Name Three - 05 (1080p WEB-DL) (Weekly) [Dual-Audio]",
    );
    assert_eq!(got.show_text, "Name One");
    assert_eq!(got.alt_names, vec!["Name Two", "Name Three"]);
    assert_eq!(got.episode, Some(5));
    let same = parse_title("[G] Name One (name one) - 05 [1080p]");
    assert!(
        same.alt_names.is_empty(),
        "an alt equal to the name is dropped"
    );
}

proptest! {
    #[test]
    fn parsing_arbitrary_text_never_panics(title in ".*") {
        let _ = parse_title(&title);
    }

    #[test]
    fn parsing_title_like_text_never_panics_and_keeps_its_invariants(
        title in "(\\[|\\]|\\(|\\)|-| |\\||,|S[0-9]{1,2}E[0-9]{1,4}|[a-zA-Z]{1,8}|[0-9]{1,5}|v[0-9]|p|Dual Audio|Multi-Subs|II|2nd Season|[\\.~_]){0,40}"
    ) {
        let got = parse_title(&title);
        prop_assert!(got.version >= 1);
        if got.episode.is_some() {
            prop_assert!(!got.is_batch || BATCH_WORD.is_match(&title));
        }
        prop_assert_eq!(got.show_text.trim(), got.show_text.as_str());
    }
}
