use std::sync::LazyLock;

use regex::Regex;

macro_rules! re {
    ($pattern:expr) => {
        LazyLock::new(|| Regex::new($pattern).expect("valid regex"))
    };
}

static LEADING_GROUP: LazyLock<Regex> = re!(r"^\s*\[([^\]]*)\]\s*");
static TRAILING_GROUP: LazyLock<Regex> = re!(
    r"(?i)(?:h\.?26[45]|x26[45]|avc|hevc|av1|aac\d?(?:\.\d)?|flac|remux|web-?dl|webrip|bluray|opus|ddp[\d.]*|10bit|hdr|mkv|\d{3,4}p)\s?-([A-Za-z][A-Za-z0-9]{1,15})\b"
);
static SEASON_EPISODE: LazyLock<Regex> =
    re!(r"(?i)\bS(\d{1,2})\s?E(\d{1,4})(?:\s*[-~]\s*E?(\d{1,4}))?(?:v(\d{1,2}))?\b");
static RANGE_BRACKETED: LazyLock<Regex> = re!(r"[\[(]\s*(\d{1,4})\s*[-~]\s*(\d{1,4})\s*[\])]");
/// An inline range has no spaces around its hyphen (`01-12`), otherwise `Mob Psycho 100 - 05` and
/// `Season 2 - 12` would read as ranges; with a tilde, spaces are allowed (`01 ~ 12`).
static RANGE_PLAIN: LazyLock<Regex> = re!(r"(?:^|\s)(\d{1,3})(?:-|\s*~\s*)(\d{1,3})(?:\s|$|\[|\()");
static DASH_EPISODE: LazyLock<Regex> =
    re!(r"(?:^|\s)-\s+(\d{1,4})(?:v(\d{1,2}))?(?:\s|$|[\[(\].])");
static EPISODE_WORD: LazyLock<Regex> = re!(r"(?i)\b(?:episode|ep)\.?\s?(\d{1,4})(?:v(\d{1,2}))?\b");
static E_ONLY: LazyLock<Regex> = re!(r"\bE(\d{2,4})(?:v(\d{1,2}))?\b");
static BARE_BEFORE_RESOLUTION: LazyLock<Regex> = re!(r"\s(\d{1,4})(?:v(\d{1,2}))?\s+\d{3,4}p\b");
static SEASON_ONLY: LazyLock<Regex> = re!(r"(?i)\bS(\d{1,2})\b");
static BATCH_WORD: LazyLock<Regex> =
    re!(r"(?i)\b(?:batch|complete|collection|box ?set|season pack|all episodes|full series)\b");
static VERSION_TAIL: LazyLock<Regex> = re!(r"(?i)(?:^|[\])\s])v(\d{1,2})(?:\s|$|\[|\()");

static TRAILING_NTH_SEASON: LazyLock<Regex> = re!(r"(?i)\s+(\d{1,2})(?:st|nd|rd|th)\s+season$");
static TRAILING_SEASON_N: LazyLock<Regex> = re!(r"(?i)\s+season\s+(\d{1,2})$");
static TRAILING_S_N: LazyLock<Regex> = re!(r"(?i)\s+S(\d{1,2})$");
static TRAILING_ROMAN: LazyLock<Regex> = re!(r"\s+(II|III|IV|V|VI|VII|VIII|IX|X)$");

static RESOLUTION_P: LazyLock<Regex> = re!(r"(?i)\b(\d{3,4})p\b");
static RESOLUTION_X: LazyLock<Regex> = re!(r"(?i)\b\d{3,4}x(\d{3,4})\b");
static RESOLUTION_4K: LazyLock<Regex> = re!(r"(?i)\b4k\b");

static SEGMENT: LazyLock<Regex> = re!(r"[\[(]([^\])]*)[\])]");
static PAREN_GROUP: LazyLock<Regex> = re!(r"\(([^()]*)\)");
static ANY_BRACKETS: LazyLock<Regex> = re!(r"[\[(][^\])]*[\])]");
static TECH_CUT: LazyLock<Regex> =
    re!(r"(?i)\s(?:\d{3,4}p|bd|blu-?ray|web-?dl|webrip|hdtv|x26[45]|h\.?26[45]|hevc|avc)\b");

static DUAL_ITEM: LazyLock<Regex> = re!(r"(?i)^dual[ _-]?audio$");
static MULTI_ITEM: LazyLock<Regex> = re!(r"(?i)^(?:multi[ _-]?subs?|multiple[ _-]?subtitles?)$");
static DUAL_TAIL: LazyLock<Regex> = re!(r"(?i)\bdual[ _-]?audio\b");
static MULTI_TAIL: LazyLock<Regex> = re!(r"(?i)\b(?:multi[ _-]?subs?|multiple[ _-]?subtitles?)\b");
static NOT_A_NAME: LazyLock<Regex> = re!(
    r"(?i)^(?:dual[ _-]?audio|multi[ _-]?(?:subs?|audio)|multiple[ _-]?subtitles?|(?:english|eng)[ _-]?subs?|vostfr|uncensored|weekly|end|batch)$"
);
static TECH_WORD: LazyLock<Regex> = re!(
    r"(?i)\b(?:\d{3,4}p|web-?dl|webrip|x26[45]|h\.?26[45]|hevc|avc|aac|flac|av1|bd|blu-?ray)\b"
);

/// The facts about a release that can be read from its title (D10, D30, D32).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedRelease {
    pub group: Option<String>,
    /// The show name as the uploader wrote it first, without group, brackets, season marker or
    /// episode marker.
    pub show_text: String,
    /// Other names the title gives for the same show: a parenthesised name, a name after `|`, the
    /// name in a trailing parenthesis (ToonsHub), each without its season marker.
    pub alt_names: Vec<String>,
    pub season: Option<u32>,
    /// `None` for a batch, a season pack or a film.
    pub episode: Option<u32>,
    /// 1 unless the title says `v2`, `v3`, ...
    pub version: u32,
    /// `"1080p"`, `"720p"`, `"2160p"`, ...
    pub resolution: Option<String>,
    pub is_batch: bool,
    pub dual_audio: bool,
    pub multi_subs: bool,
}

struct Marker {
    start: usize,
    end: usize,
    season: Option<u32>,
    episode: Option<u32>,
    version: Option<u32>,
    range: bool,
}

fn number(text: Option<regex::Match>) -> Option<u32> {
    text.and_then(|m| m.as_str().parse().ok())
}

fn looks_like_year(n: u32) -> bool {
    (1900..=2100).contains(&n)
}

fn find_marker(rest: &str) -> Option<Marker> {
    if let Some(c) = SEASON_EPISODE.captures(rest) {
        let whole = c.get(0)?;
        return Some(Marker {
            start: whole.start(),
            end: whole.end(),
            season: number(c.get(1)),
            episode: if c.get(3).is_some() {
                None
            } else {
                number(c.get(2))
            },
            version: number(c.get(4)),
            range: c.get(3).is_some(),
        });
    }
    for pattern in [&RANGE_BRACKETED, &RANGE_PLAIN] {
        for c in pattern.captures_iter(rest) {
            let (Some(whole), Some(a), Some(b)) = (c.get(0), number(c.get(1)), number(c.get(2)))
            else {
                continue;
            };
            if looks_like_year(a) && looks_like_year(b) {
                continue;
            }
            return Some(Marker {
                start: whole.start(),
                end: whole.end(),
                season: None,
                episode: None,
                version: None,
                range: true,
            });
        }
    }
    for pattern in [
        &DASH_EPISODE,
        &EPISODE_WORD,
        &E_ONLY,
        &BARE_BEFORE_RESOLUTION,
    ] {
        if let Some(c) = pattern.captures(rest) {
            let whole = c.get(0)?;
            let (Some(episode), version) = (number(c.get(1)), number(c.get(2))) else {
                continue;
            };
            return Some(Marker {
                start: whole.start(),
                end: whole.end(),
                season: None,
                episode: Some(episode),
                version,
                range: false,
            });
        }
    }
    let c = SEASON_ONLY.captures(rest)?;
    let whole = c.get(0)?;
    Some(Marker {
        start: whole.start(),
        end: whole.end(),
        season: number(c.get(1)),
        episode: None,
        version: None,
        range: false,
    })
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn trim_separators(text: &str) -> String {
    collapse(text)
        .trim_matches(|c: char| c.is_whitespace() || "-–—:~.|".contains(c))
        .to_string()
}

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

/// Removes one trailing season marker (`S2`, `Season 2`, `2nd Season`, a Roman numeral after at
/// least two words) and returns the cleaned name and the season.
fn strip_season(name: &str) -> (String, Option<u32>) {
    for pattern in [&TRAILING_NTH_SEASON, &TRAILING_SEASON_N, &TRAILING_S_N] {
        if let Some(c) = pattern.captures(name)
            && let (Some(whole), Some(season)) = (c.get(0), number(c.get(1)))
        {
            return (name[..whole.start()].trim().to_string(), Some(season));
        }
    }
    if let Some(c) = TRAILING_ROMAN.captures(name)
        && let Some(whole) = c.get(0)
        && name[..whole.start()].split_whitespace().next().is_some()
        && let Some(season) = c.get(1).and_then(|m| roman(m.as_str()))
    {
        return (name[..whole.start()].trim().to_string(), Some(season));
    }
    (name.trim().to_string(), None)
}

fn is_a_name(candidate: &str) -> bool {
    let c = candidate.trim();
    c.chars().any(|ch| ch.is_alphabetic())
        && !c.chars().all(|ch| ch.is_ascii_digit())
        && !NOT_A_NAME.is_match(c)
        && !TECH_WORD.is_match(c)
}

fn resolution(title: &str) -> Option<String> {
    if let Some(c) = RESOLUTION_P.captures(title) {
        return Some(format!("{}p", &c[1]));
    }
    if let Some(c) = RESOLUTION_X.captures(title) {
        return Some(format!("{}p", &c[1]));
    }
    RESOLUTION_4K.is_match(title).then(|| "2160p".to_string())
}

/// Dots and underscores separate words in titles that have no spaces at all.
fn normalise(title: &str) -> String {
    let title = title.trim();
    if title.contains(' ') {
        title.to_string()
    } else {
        title.replace(['.', '_'], " ")
    }
}

fn split_group(title: &str) -> (Option<String>, &str) {
    if let Some(c) = LEADING_GROUP.captures(title)
        && let Some(whole) = c.get(0)
    {
        let group = c[1].trim().to_string();
        return ((!group.is_empty()).then_some(group), &title[whole.end()..]);
    }
    let group = TRAILING_GROUP
        .captures_iter(title)
        .last()
        .map(|c| c[1].to_string());
    (group, title)
}

/// The tags (D30). A tag counts when it is a whole item of a bracketed or parenthesised list, or a
/// word after the episode marker; a tag inside the show name does not count.
fn tags(rest: &str, tail: &str) -> (bool, bool) {
    let mut dual = DUAL_TAIL.is_match(tail);
    let mut multi = MULTI_TAIL.is_match(tail);
    for segment in SEGMENT.captures_iter(rest) {
        for item in segment[1].split([',', '/', '|']) {
            let item = item.trim();
            dual |= DUAL_ITEM.is_match(item);
            multi |= MULTI_ITEM.is_match(item);
        }
    }
    (dual, multi)
}

fn push_alt(alts: &mut Vec<String>, primary: &str, candidate: &str, season: &mut Option<u32>) {
    let (name, found) = strip_season(&trim_separators(candidate));
    let name = trim_separators(&name);
    if season.is_none() {
        *season = found;
    }
    if name.is_empty()
        || !is_a_name(&name)
        || name.eq_ignore_ascii_case(primary)
        || alts.iter().any(|a| a.eq_ignore_ascii_case(&name))
    {
        return;
    }
    alts.push(name);
}

pub fn parse_title(title: &str) -> ParsedRelease {
    let normalised = normalise(title);
    let (group, rest) = split_group(&normalised);
    let marker = find_marker(rest);

    let (before, tail) = match &marker {
        Some(m) => (&rest[..m.start], &rest[m.end..]),
        None => {
            let cut = TECH_CUT
                .find(rest)
                .map(|m| m.start())
                .into_iter()
                .chain(rest.find('['))
                .min()
                .unwrap_or(rest.len());
            (&rest[..cut], &rest[cut..])
        }
    };

    // The name: what comes before the marker without brackets, up to a `|`.
    let before_without_parens = PAREN_GROUP.replace_all(before, " ");
    let before_plain = ANY_BRACKETS.replace_all(&before_without_parens, " ");
    let first_part = before_plain.split('|').next().unwrap_or_default();
    let (primary, name_season) = strip_season(&trim_separators(first_part));
    let primary = trim_separators(&primary);

    let mut season = marker.as_ref().and_then(|m| m.season).or(name_season);
    let mut alt_names: Vec<String> = Vec::new();
    for group in PAREN_GROUP.captures_iter(before) {
        for item in group[1].split(',') {
            push_alt(&mut alt_names, &primary, item, &mut season);
        }
    }
    for piece in before_plain.split('|').skip(1) {
        push_alt(&mut alt_names, &primary, piece, &mut season);
    }
    for group in PAREN_GROUP.captures_iter(tail) {
        for item in group[1].split(',') {
            push_alt(&mut alt_names, &primary, item, &mut season);
        }
    }
    if let Some((_, after_bar)) = tail.split_once('|') {
        let cut = after_bar.find(['[', '(']).unwrap_or(after_bar.len());
        push_alt(&mut alt_names, &primary, &after_bar[..cut], &mut season);
    }

    let (dual_audio, multi_subs) = tags(rest, tail);
    let marker_version = marker.as_ref().and_then(|m| m.version);
    let version = marker_version
        .or_else(|| number(VERSION_TAIL.captures(tail).and_then(|c| c.get(1))))
        .unwrap_or(1)
        .max(1);
    let episode = marker.as_ref().and_then(|m| m.episode);
    let ranged = marker.as_ref().is_some_and(|m| m.range);
    let is_batch = ranged || BATCH_WORD.is_match(rest) || (episode.is_none() && season.is_some());

    ParsedRelease {
        group,
        show_text: primary,
        alt_names,
        season,
        episode,
        version,
        resolution: resolution(rest),
        is_batch,
        dual_audio,
        multi_subs,
    }
}

#[cfg(test)]
mod tests;
