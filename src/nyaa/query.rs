/// D19: at most this many of the show's titles go into one query.
pub const MAX_TITLES: usize = 6;

/// Nyaa answered a query of over 800 characters correctly, so this keeps a wide margin (M3.2 notes).
const MAX_QUERY_CHARS: usize = 700;

/// A tag as a query fragment: Nyaa matches these spellings as separate phrases, and an OR group of
/// them finds all of them in one request (M3.2 notes). The selector still checks the title (D30).
pub const DUAL_AUDIO_TERM: &str = "(\"Dual-Audio\"|\"Dual Audio\"|\"DualAudio\")";
pub const MULTI_SUBS_TERM: &str =
    "(\"Multi-Subs\"|\"Multi Subs\"|\"MultiSub\"|\"MultiSubs\"|\"Multiple Subtitles\")";

/// The query fragments for the tags a show requires (D30).
pub fn tag_terms(require_dual_audio: bool, require_multi_subs: bool) -> Vec<String> {
    let mut terms = Vec::new();
    if require_dual_audio {
        terms.push(DUAL_AUDIO_TERM.to_string());
    }
    if require_multi_subs {
        terms.push(MULTI_SUBS_TERM.to_string());
    }
    terms
}

/// What to ask Nyaa for (D19). `titles` are the show's titles, primary first; they all go into one
/// request.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchQuery {
    pub titles: Vec<String>,
    /// Only when the effective group list has exactly one entry (D19).
    pub group: Option<String>,
    pub resolution: String,
    pub trusted_only: bool,
    /// Ready query fragments, see `tag_terms`.
    pub tag_terms: Vec<String>,
    /// A per-show `search_query`: replaces the title group, used exactly as typed.
    pub custom_terms: Option<String>,
}

const APOSTROPHES: [char; 5] = ['\'', '\u{2019}', '\u{2018}', '`', '\u{b4}'];

/// Removes `[...]`, `(...)`, `{...}` and the full-width `【...】` including their contents.
fn strip_brackets(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut stack: Vec<char> = Vec::new();
    for c in raw.chars() {
        match c {
            '[' => stack.push(']'),
            '(' => stack.push(')'),
            '{' => stack.push('}'),
            '【' => stack.push('】'),
            _ if stack.last() == Some(&c) => {
                stack.pop();
            }
            _ if stack.is_empty() => out.push(c),
            _ => {}
        }
    }
    out
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn usable(phrase: &str) -> bool {
    phrase.chars().any(|c| c.is_ascii_alphanumeric())
}

/// The phrases one title becomes (D19): brackets and their text removed, every punctuation mark a
/// space, spaces collapsed. A title with an apostrophe gives two phrases, one that keeps it and one
/// that deletes it, because releases use both spellings (`Returner's` and `Returners` return
/// different sets), and a leading `The`, `A` or `An` is dropped (`strip_leading_article`). A title
/// with no Latin letter or digit (a native-script title) gives none.
pub fn title_phrases(raw: &str) -> Vec<String> {
    let text = strip_brackets(raw);
    let has_apostrophe = text.contains(APOSTROPHES);
    let build = |keep_apostrophe: bool| {
        let mapped: String = text
            .chars()
            .filter_map(|c| {
                if APOSTROPHES.contains(&c) {
                    keep_apostrophe.then_some('\'')
                } else if c.is_alphanumeric() {
                    Some(c)
                } else {
                    Some(' ')
                }
            })
            .collect();
        strip_leading_article(&collapse(&mapped))
    };
    let mut phrases = vec![build(true)];
    if has_apostrophe {
        phrases.push(build(false));
    }
    let mut out: Vec<String> = Vec::new();
    for phrase in phrases {
        if usable(&phrase) && !out.iter().any(|p| p.eq_ignore_ascii_case(&phrase)) {
            out.push(phrase);
        }
    }
    out
}

/// Uploaders write `A Returners Magic` or just `Returners Magic` for `The Returner's Magic`, and a
/// quoted phrase must match adjacently, so a leading `the`, `a` or `an` is dropped (a shorter phrase
/// only widens the match), as long as two words remain.
fn strip_leading_article(phrase: &str) -> String {
    let mut words = phrase.split(' ');
    let first = words.next().unwrap_or_default();
    let rest: Vec<&str> = words.collect();
    if rest.len() >= 2 && ["the", "a", "an"].contains(&first.to_ascii_lowercase().as_str()) {
        rest.join(" ")
    } else {
        phrase.to_string()
    }
}

fn clean_word(text: &str) -> String {
    collapse(&text.replace(['"', '|', '(', ')'], " "))
}

impl SearchQuery {
    /// Every phrase of the title group, deduplicated, at most `MAX_TITLES` titles, and trimmed from the
    /// end until the whole query is short enough. The first phrase is never dropped.
    pub fn phrases(&self) -> Vec<String> {
        let mut phrases: Vec<String> = Vec::new();
        let mut titles_used = 0;
        for title in &self.titles {
            if titles_used >= MAX_TITLES {
                break;
            }
            let before = phrases.len();
            for phrase in title_phrases(title) {
                if !phrases.iter().any(|p| p.eq_ignore_ascii_case(&phrase)) {
                    phrases.push(phrase);
                }
            }
            if phrases.len() > before {
                titles_used += 1;
            }
        }
        let budget = MAX_QUERY_CHARS.saturating_sub(self.fixed_part().chars().count());
        while phrases.len() > 1 && group_text(&phrases).chars().count() > budget {
            phrases.pop();
        }
        phrases
    }

    fn fixed_part(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if let Some(group) = &self.group {
            parts.push(clean_word(group));
        }
        parts.push(clean_word(&self.resolution));
        parts.extend(self.tag_terms.iter().cloned());
        parts.retain(|p| !p.is_empty());
        parts.join(" ")
    }

    /// The `q` value, or `None` when there is no usable title and no custom query.
    pub fn terms(&self) -> Option<String> {
        let title_part = match self.custom_terms.as_deref().map(str::trim) {
            Some(custom) if !custom.is_empty() => custom.to_string(),
            _ => {
                let phrases = self.phrases();
                if phrases.is_empty() {
                    return None;
                }
                group_text(&phrases)
            }
        };
        let mut parts: Vec<String> = Vec::new();
        if let Some(group) = &self.group {
            parts.push(clean_word(group));
        }
        parts.push(title_part);
        parts.push(clean_word(&self.resolution));
        parts.extend(self.tag_terms.iter().cloned());
        parts.retain(|p| !p.is_empty());
        Some(parts.join(" "))
    }

    /// The feed address (D9): `{base_url}/?page=rss&q=..&c=<category>&f=<0|2>`. Neither sort
    /// parameter is sent, because Nyaa ignores them and answers newest first.
    pub fn url(&self, base_url: &str, category: &str) -> Option<String> {
        let terms = self.terms()?;
        Some(format!(
            "{}/?page=rss&q={}&c={}&f={}",
            base_url.trim_end_matches('/'),
            percent_encode(&terms),
            category,
            if self.trusted_only { 2 } else { 0 }
        ))
    }
}

/// One phrase is quoted; several become an OR group of quoted phrases.
fn group_text(phrases: &[String]) -> String {
    match phrases {
        [one] => format!("\"{one}\""),
        many => format!(
            "({})",
            many.iter()
                .map(|p| format!("\"{p}\""))
                .collect::<Vec<_>>()
                .join("|")
        ),
    }
}

/// `application/x-www-form-urlencoded` for a query value: a space is `+`.
fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            b' ' => out.push('+'),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(titles: &[&str]) -> SearchQuery {
        SearchQuery {
            titles: titles.iter().map(|t| t.to_string()).collect(),
            resolution: "1080p".into(),
            ..SearchQuery::default()
        }
    }

    #[test]
    fn one_title_is_a_quoted_phrase_followed_by_the_resolution() {
        assert_eq!(
            query(&["Sousou no Frieren"]).terms().unwrap(),
            "\"Sousou no Frieren\" 1080p"
        );
    }

    #[test]
    fn several_titles_become_one_or_group() {
        let q = query(&["Sousou no Frieren", "Frieren Beyond Journeys End"]);
        assert_eq!(
            q.terms().unwrap(),
            "(\"Sousou no Frieren\"|\"Frieren Beyond Journeys End\") 1080p"
        );
    }

    #[test]
    fn at_most_six_titles_are_used() {
        let q = query(&["a1", "b2", "c3", "d4", "e5", "f6", "g7", "h8"]);
        assert_eq!(q.phrases(), vec!["a1", "b2", "c3", "d4", "e5", "f6"]);
    }

    #[test]
    fn brackets_and_their_text_are_removed_and_punctuation_becomes_a_space() {
        assert_eq!(
            title_phrases("Re:Zero kara Hajimeru Isekai Seikatsu [TV] (2016)"),
            vec!["Re Zero kara Hajimeru Isekai Seikatsu"]
        );
        assert_eq!(
            title_phrases("Fate/stay night: Unlimited Blade Works"),
            vec!["Fate stay night Unlimited Blade Works"]
        );
        assert_eq!(
            title_phrases("Mushoku Tensei - Isekai   Ittara"),
            vec!["Mushoku Tensei Isekai Ittara"]
        );
        assert_eq!(
            title_phrases("Title 【Special】 {x} end"),
            vec!["Title end"]
        );
    }

    #[test]
    fn a_title_with_an_apostrophe_gives_both_spellings() {
        assert_eq!(
            title_phrases("The Returner's Magic Should Be Special"),
            vec![
                "Returner's Magic Should Be Special",
                "Returners Magic Should Be Special"
            ]
        );
        assert_eq!(
            title_phrases("Frieren\u{2019}s Journey"),
            vec!["Frieren's Journey", "Frierens Journey"]
        );
        let q = query(&["Returner's Magic"]);
        assert_eq!(
            q.terms().unwrap(),
            "(\"Returner's Magic\"|\"Returners Magic\") 1080p"
        );
    }

    #[test]
    fn a_leading_article_is_dropped_when_two_words_remain() {
        assert_eq!(
            title_phrases("The Promised Neverland"),
            vec!["Promised Neverland"]
        );
        assert_eq!(title_phrases("A Silent Voice"), vec!["Silent Voice"]);
        assert_eq!(
            title_phrases("an Ordinary Day Out"),
            vec!["Ordinary Day Out"]
        );
        assert_eq!(
            title_phrases("The Rock"),
            vec!["The Rock"],
            "one word left is not enough"
        );
        assert_eq!(title_phrases("The"), vec!["The"]);
        assert_eq!(
            title_phrases("Theory of Everything"),
            vec!["Theory of Everything"],
            "only whole words count"
        );
        assert_eq!(title_phrases("Another World"), vec!["Another World"]);
        assert_eq!(
            query(&["The Returner's Magic Should Be Special"])
                .terms()
                .unwrap(),
            "(\"Returner's Magic Should Be Special\"|\"Returners Magic Should Be Special\") 1080p"
        );
    }

    #[test]
    fn quotes_and_bars_inside_a_title_cannot_break_the_query() {
        assert_eq!(
            title_phrases("Say \"Hello\" | World"),
            vec!["Say Hello World"]
        );
        let q = query(&["Z \"B\" | C"]);
        assert_eq!(q.terms().unwrap(), "\"Z B C\" 1080p");
    }

    #[test]
    fn titles_are_deduplicated_ignoring_case_and_native_script_titles_are_skipped() {
        let q = query(&[
            "Frieren",
            "FRIEREN",
            "frieren!",
            "葬送のフリーレン",
            "Sousou no Frieren",
        ]);
        assert_eq!(q.phrases(), vec!["Frieren", "Sousou no Frieren"]);
        assert!(title_phrases("葬送のフリーレン").is_empty());
        assert!(title_phrases("  [only a bracket]  ").is_empty());
        assert!(title_phrases("!!!").is_empty());
    }

    #[test]
    fn a_native_script_title_does_not_use_up_one_of_the_six_slots() {
        let q = query(&["葬送のフリーレン", "a1", "b2", "c3", "d4", "e5", "f6", "g7"]);
        assert_eq!(q.phrases().len(), 6);
        assert_eq!(q.phrases()[0], "a1");
    }

    #[test]
    fn the_group_comes_first_then_the_titles_then_resolution_and_tags() {
        let mut q = query(&["Frieren"]);
        q.group = Some("Judas".into());
        q.tag_terms = tag_terms(true, true);
        assert_eq!(
            q.terms().unwrap(),
            format!("Judas \"Frieren\" 1080p {DUAL_AUDIO_TERM} {MULTI_SUBS_TERM}")
        );
    }

    #[test]
    fn tag_terms_exist_only_for_required_tags() {
        assert!(tag_terms(false, false).is_empty());
        assert_eq!(tag_terms(true, false), vec![DUAL_AUDIO_TERM.to_string()]);
        assert_eq!(tag_terms(false, true), vec![MULTI_SUBS_TERM.to_string()]);
    }

    #[test]
    fn a_custom_query_replaces_the_title_group_only() {
        let mut q = query(&["Frieren"]);
        q.group = Some("Judas".into());
        q.custom_terms = Some("  Sousou no Frieren S2  ".into());
        assert_eq!(q.terms().unwrap(), "Judas Sousou no Frieren S2 1080p");
        q.custom_terms = Some("   ".into());
        assert_eq!(
            q.terms().unwrap(),
            "Judas \"Frieren\" 1080p",
            "a blank override is ignored"
        );
    }

    #[test]
    fn without_a_usable_title_or_override_there_is_no_query() {
        assert_eq!(query(&[]).terms(), None);
        assert_eq!(query(&["葬送のフリーレン"]).terms(), None);
        assert_eq!(query(&[]).url("https://nyaa.si", "1_2"), None);
        let mut q = query(&[]);
        q.custom_terms = Some("anything".into());
        assert_eq!(q.terms().unwrap(), "anything 1080p");
    }

    #[test]
    fn the_url_has_the_category_the_filter_and_no_sort_parameters() {
        let mut q = query(&["Sousou no Frieren", "Frieren"]);
        let url = q.url("https://nyaa.si/", "1_2").unwrap();
        assert_eq!(
            url,
            "https://nyaa.si/?page=rss&q=%28%22Sousou+no+Frieren%22%7C%22Frieren%22%29+1080p&c=1_2&f=0"
        );
        assert!(!url.contains("&s=") && !url.contains("&o="));
        q.trusted_only = true;
        assert!(
            q.url("https://nyaa.si", "1_2")
                .unwrap()
                .ends_with("&c=1_2&f=2")
        );
        assert!(
            q.url("http://127.0.0.1:9/", "1_2")
                .unwrap()
                .starts_with("http://127.0.0.1:9/?page=rss&q=")
        );
    }

    #[test]
    fn non_ascii_characters_are_percent_encoded_as_utf8() {
        let q = query(&["Café Spécial"]);
        let url = q.url("https://nyaa.si", "1_2").unwrap();
        assert!(url.contains("Caf%C3%A9+Sp%C3%A9cial"), "{url}");
    }

    #[test]
    fn a_long_query_loses_its_last_titles_but_never_its_first() {
        let stem = "Kyouran Reijou Nia Liston Byoujaku Reijou ni Tensei shita Kamigoroshi no Bujin no Karei Naru Musouroku";
        let long: Vec<String> = (0..6).map(|i| format!("{stem} {i}")).collect();
        let mut q = SearchQuery {
            titles: long,
            resolution: "1080p".into(),
            group: Some("Judas".into()),
            tag_terms: tag_terms(true, true),
            ..SearchQuery::default()
        };
        let terms = q.terms().unwrap();
        assert!(terms.chars().count() <= 700, "{}", terms.chars().count());
        assert!(q.phrases().len() < 6 && !q.phrases().is_empty());
        assert!(terms.contains(&format!("{stem} 0")));
        q.titles.truncate(1);
        assert_eq!(q.phrases().len(), 1);
    }

    #[test]
    fn the_group_and_resolution_cannot_inject_operators() {
        let mut q = query(&["Frieren"]);
        q.group = Some("Eve\"|\"il (x)".into());
        q.resolution = "1080p\"".into();
        assert_eq!(q.terms().unwrap(), "Eve il x \"Frieren\" 1080p");
    }
}
