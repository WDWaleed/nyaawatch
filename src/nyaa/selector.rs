use std::cmp::Ordering;
use std::collections::BTreeSet;

use unicode_normalization::UnicodeNormalization;

use super::feed::Release;
use super::matcher::{ParsedRelease, parse_title};
use crate::store::Candidate;

/// D32: a release is accepted when its best similarity to a tracked title is at least this.
pub const MIN_SIMILARITY: f64 = 0.6;
/// D32: a pick whose similarity is below this is `Uncertain`.
pub const CONFIDENT_SIMILARITY: f64 = 0.75;
/// D32: an `Uncertain` result stores this many candidates.
pub const MAX_CANDIDATES: usize = 5;

/// What the show asks for (D10, D19, D30). Build it with `Preferences::effective` (M3.4 notes).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Preferences {
    pub resolution: String,
    pub exclude_terms: Vec<String>,
    /// In order of preference; the order ranks the results.
    pub groups: Vec<String>,
    /// Whether `groups` also excludes other groups (D19, D30).
    pub groups_are_allow_list: bool,
    pub require_dual_audio: bool,
    pub require_multi_subs: bool,
    pub trusted_only: bool,
}

/// What to look for: the tracked title and its aliases, and the episode number as releases write it
/// (`number + episode_offset`, D17).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub titles: Vec<String>,
    pub episode: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Rejection {
    /// The title names another episode, or none.
    Episode,
    Batch,
    /// Similarity to every tracked title is below the minimum.
    WrongShow {
        score: f64,
    },
    OtherSeason,
    Resolution,
    ExcludedTerm(String),
    MissingDualAudio,
    MissingMultiSubs,
    GroupNotAllowed,
    NotTrusted,
    /// Other releases with seeders exist.
    NoSeeders,
    /// A valid candidate that ranks below the chosen one (or below the listed candidates).
    Outranked,
}

impl Rejection {
    /// The words shown by the search preview.
    pub fn describe(&self) -> String {
        match self {
            Rejection::Episode => "wrong episode".into(),
            Rejection::Batch => "batch".into(),
            Rejection::WrongShow { score } => format!("different show (similarity {score:.2})"),
            Rejection::OtherSeason => "other season".into(),
            Rejection::Resolution => "wrong resolution".into(),
            Rejection::ExcludedTerm(term) => format!("contains excluded term \"{term}\""),
            Rejection::MissingDualAudio => "no dual-audio tag".into(),
            Rejection::MissingMultiSubs => "no multi-subs tag".into(),
            Rejection::GroupNotAllowed => "group not in the allowed list".into(),
            Rejection::NotTrusted => "not a trusted uploader".into(),
            Rejection::NoSeeders => "no seeders while other releases have some".into(),
            Rejection::Outranked => "ranked below the chosen release".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pick {
    pub release: Release,
    pub score: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Found(Pick),
    NotFound,
    /// Never downloaded automatically (D32).
    Uncertain {
        reason: String,
        candidates: Vec<Candidate>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Selection {
    pub outcome: Outcome,
    pub rejected: Vec<(Release, Rejection)>,
}

// ---------------------------------------------------------------- title normalisation (D32 b)

const APOSTROPHES: [char; 5] = ['\'', '\u{2019}', '\u{2018}', '`', '\u{b4}'];

fn roman(text: &str) -> Option<u32> {
    Some(match text {
        "II" => 2,
        "III" => 3,
        "IV" => 4,
        "V" => 5,
        "VI" => 6,
        "VII" => 7,
        "VIII" => 8,
        "IX" => 9,
        "X" => 10,
        _ => return None,
    })
}

fn ordinal(token: &str) -> Option<u32> {
    let digits = token
        .strip_suffix("st")
        .or_else(|| token.strip_suffix("nd"))
        .or_else(|| token.strip_suffix("rd"))
        .or_else(|| token.strip_suffix("th"))?;
    digits.parse().ok().filter(|n| (1..=99).contains(n))
}

/// The tokens of a title and its season. NFKC, lower case, apostrophes deleted (`Returner's` and
/// `Returners` must meet), every other non-alphanumeric character a space, the words `the`, `a` and
/// `an` dropped, season markers (`2nd season`, `season 2`, `s2`, a trailing Roman numeral) turned
/// into one token `sN` and a first-season marker dropped.
pub fn normalise(title: &str) -> (BTreeSet<String>, Option<u32>) {
    let folded: String = title.nfkc().collect();
    let mut words: Vec<String> = folded.split_whitespace().map(str::to_string).collect();
    // A Roman numeral is recognised before lower-casing, after at least one other word.
    let mut season = None;
    if words.len() >= 2
        && let Some(last) = words.last()
        && let Some(n) = roman(last.trim_matches(|c: char| !c.is_alphanumeric()))
    {
        season = Some(n);
        words.pop();
    }
    let cleaned: String = words
        .join(" ")
        .to_lowercase()
        .chars()
        .filter_map(|c| {
            if APOSTROPHES.contains(&c) {
                None
            } else if c.is_alphanumeric() {
                Some(c)
            } else {
                Some(' ')
            }
        })
        .collect();
    let raw: Vec<&str> = cleaned.split_whitespace().collect();
    let mut tokens = BTreeSet::new();
    let mut i = 0;
    while i < raw.len() {
        let token = raw[i];
        let next = raw.get(i + 1).copied();
        let seasoned = if let (Some(n), Some("season")) = (ordinal(token), next) {
            i += 1;
            Some(n)
        } else if token == "season"
            && next.is_some_and(|n| n.chars().all(|c| c.is_ascii_digit()) && !n.is_empty())
        {
            i += 1;
            next.and_then(|n| n.parse().ok())
        } else {
            token
                .strip_prefix('s')
                .filter(|d| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()))
                .and_then(|d| d.parse().ok())
        };
        match seasoned {
            Some(n) => season = season.or(Some(n)),
            None => {
                if !["the", "a", "an"].contains(&token) {
                    tokens.insert(token.to_string());
                }
            }
        }
        i += 1;
    }
    if let Some(n) = season.filter(|n| *n >= 2) {
        tokens.insert(format!("s{n}"));
    }
    (tokens, season)
}

fn jaccard(a: &BTreeSet<String>, b: &BTreeSet<String>) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let shared = a.intersection(b).count() as f64;
    let all = a.union(b).count() as f64;
    shared / all
}

/// The season a title carries; no marker and the first season are the same (D32 c).
fn season_or_first(season: Option<u32>) -> u32 {
    season.unwrap_or(1)
}

struct TrackedTitle {
    tokens: BTreeSet<String>,
    season: u32,
}

fn tracked(titles: &[String]) -> Vec<TrackedTitle> {
    titles
        .iter()
        .map(|t| {
            let (tokens, season) = normalise(t);
            TrackedTitle {
                tokens,
                season: season_or_first(season),
            }
        })
        .filter(|t| !t.tokens.is_empty())
        .collect()
}

/// The best similarity between any name of the release and any tracked title, and the season of
/// the tracked title that gave it (the first one on a tie).
fn best_match(parsed: &ParsedRelease, tracked: &[TrackedTitle]) -> Option<(f64, u32)> {
    let release_season = parsed.season;
    let names = std::iter::once(parsed.show_text.as_str())
        .chain(parsed.alt_names.iter().map(String::as_str));
    let mut best: Option<(f64, u32)> = None;
    for name in names {
        let (mut tokens, _) = normalise(name);
        if let Some(n) = release_season.filter(|n| *n >= 2) {
            tokens.insert(format!("s{n}"));
        }
        for title in tracked {
            let score = jaccard(&tokens, &title.tokens);
            if best.is_none_or(|(b, _)| score > b) {
                best = Some((score, title.season));
            }
        }
    }
    best
}

/// The similarity of two titles as `select` computes it (exposed for tests and the preview).
pub fn similarity(a: &str, b: &str) -> f64 {
    jaccard(&normalise(a).0, &normalise(b).0)
}

// ---------------------------------------------------------------- selection (D10)

struct Scored {
    release: Release,
    parsed: ParsedRelease,
    score: f64,
}

fn group_position(prefs: &Preferences, group: &Option<String>) -> usize {
    group
        .as_deref()
        .and_then(|g| prefs.groups.iter().position(|p| p.eq_ignore_ascii_case(g)))
        .unwrap_or(prefs.groups.len())
}

/// D10's total order: group position, trusted, higher version, more seeders, newer, smaller hash.
fn rank(prefs: &Preferences, a: &Scored, b: &Scored) -> Ordering {
    group_position(prefs, &a.parsed.group)
        .cmp(&group_position(prefs, &b.parsed.group))
        .then(b.release.trusted.cmp(&a.release.trusted))
        .then(b.parsed.version.cmp(&a.parsed.version))
        .then(b.release.seeders.cmp(&a.release.seeders))
        .then(b.release.published_at.cmp(&a.release.published_at))
        .then(a.release.info_hash.cmp(&b.release.info_hash))
}

fn as_candidate(c: &Scored) -> Candidate {
    Candidate {
        title: c.release.title.clone(),
        info_hash: c.release.info_hash.clone(),
        link: c.release.torrent_url.clone(),
        score: c.score,
    }
}

pub fn select(releases: &[Release], target: &Target, prefs: &Preferences) -> Selection {
    let titles = tracked(&target.titles);
    let mut rejected: Vec<(Release, Rejection)> = Vec::new();
    // Releases that name the right episode, are not batches and look like the show.
    let mut similar: Vec<Scored> = Vec::new();

    for release in releases {
        let parsed = parse_title(&release.title);
        // A batch parses to no single episode; it is named as a batch because that is the useful reason.
        if parsed.is_batch {
            rejected.push((release.clone(), Rejection::Batch));
            continue;
        }
        if parsed.episode.and_then(|e| i32::try_from(e).ok()) != Some(target.episode) {
            rejected.push((release.clone(), Rejection::Episode));
            continue;
        }
        let score = best_match(&parsed, &titles).map_or(0.0, |(s, _)| s);
        if score < MIN_SIMILARITY {
            rejected.push((release.clone(), Rejection::WrongShow { score }));
            continue;
        }
        similar.push(Scored {
            release: release.clone(),
            parsed,
            score,
        });
    }

    // The season the tracked title asks for: the one of the title that matched best (D32 c).
    let want = similar
        .iter()
        .filter_map(|c| best_match(&c.parsed, &titles))
        .fold(None::<(f64, u32)>, |best, found| match best {
            Some((s, _)) if s >= found.0 => best,
            _ => Some(found),
        })
        .map(|(_, season)| season);

    let mut season_ok: Vec<Scored> = Vec::new();
    let mut other_season: Vec<Scored> = Vec::new();
    for c in similar {
        match want {
            Some(w) if season_or_first(c.parsed.season) != w => other_season.push(c),
            _ => season_ok.push(c),
        }
    }

    // D32 (c): "no candidate carries the wanted season", before the remaining filters are applied.
    let wanted_season_seen = !season_ok.is_empty();
    let mut survivors: Vec<Scored> = Vec::new();
    for c in season_ok {
        match other_checks(&c, prefs) {
            Some(reason) => rejected.push((c.release, reason)),
            None => survivors.push(c),
        }
    }
    survivors.sort_by(|a, b| rank(prefs, a, b));

    // Zero-seeder results only count when nothing else is left.
    if survivors.iter().any(|c| c.release.seeders > 0) {
        let (alive, dead): (Vec<_>, Vec<_>) =
            survivors.into_iter().partition(|c| c.release.seeders > 0);
        rejected.extend(dead.into_iter().map(|c| (c.release, Rejection::NoSeeders)));
        survivors = alive;
    }

    let uncertain_seasons = !wanted_season_seen && !other_season.is_empty();
    let outcome = if uncertain_seasons {
        let mut others: Vec<&Scored> = other_season.iter().collect();
        others.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(Ordering::Equal)
                .then(rank(prefs, a, b))
        });
        Outcome::Uncertain {
            reason: format!(
                "releases of the right episode carry another season than season {}",
                want.unwrap_or(1)
            ),
            candidates: others
                .into_iter()
                .take(MAX_CANDIDATES)
                .map(as_candidate)
                .collect(),
        }
    } else if let Some(top) = survivors.first() {
        if top.score < CONFIDENT_SIMILARITY {
            Outcome::Uncertain {
                reason: format!(
                    "the best match is only {:.0}% similar to the tracked title",
                    top.score * 100.0
                ),
                candidates: survivors
                    .iter()
                    .take(MAX_CANDIDATES)
                    .map(as_candidate)
                    .collect(),
            }
        } else {
            Outcome::Found(Pick {
                release: top.release.clone(),
                score: top.score,
            })
        }
    } else {
        Outcome::NotFound
    };
    let listed = match &outcome {
        Outcome::Found(_) => 1,
        Outcome::Uncertain { .. } if !uncertain_seasons => MAX_CANDIDATES.min(survivors.len()),
        _ => survivors.len(),
    };
    rejected.extend(
        survivors
            .into_iter()
            .skip(listed)
            .map(|c| (c.release, Rejection::Outranked)),
    );
    rejected.extend(
        other_season
            .into_iter()
            .map(|c| (c.release, Rejection::OtherSeason)),
    );
    Selection { outcome, rejected }
}
/// Resolution, excluded terms, tags, group and trust (D10 step 4).
fn other_checks(c: &Scored, prefs: &Preferences) -> Option<Rejection> {
    let found = c.parsed.resolution.as_deref();
    if !prefs.resolution.trim().is_empty()
        && found.is_none_or(|r| !r.eq_ignore_ascii_case(prefs.resolution.trim()))
    {
        return Some(Rejection::Resolution);
    }
    let lower = c.release.title.to_lowercase();
    for term in &prefs.exclude_terms {
        let t = term.trim().to_lowercase();
        if !t.is_empty() && lower.contains(&t) {
            return Some(Rejection::ExcludedTerm(term.trim().to_string()));
        }
    }
    if prefs.require_dual_audio && !c.parsed.dual_audio {
        return Some(Rejection::MissingDualAudio);
    }
    if prefs.require_multi_subs && !c.parsed.multi_subs {
        return Some(Rejection::MissingMultiSubs);
    }
    if prefs.groups_are_allow_list
        && !prefs.groups.is_empty()
        && group_position(prefs, &c.parsed.group) >= prefs.groups.len()
    {
        return Some(Rejection::GroupNotAllowed);
    }
    if prefs.trusted_only && !c.release.trusted {
        return Some(Rejection::NotTrusted);
    }
    None
}

#[cfg(test)]
mod tests;
