use super::query::{SearchQuery, tag_terms};
use super::selector::Preferences;
use crate::config::Config;
use crate::store::Show;

/// What a show asks of a release: its own values where it has them, otherwise `[release]` (D10, D19,
/// D30). The group list also excludes other groups, except that the default groups stop doing so when
/// a tag is required, because they may not publish such releases (D30); a per-show `groups` list is
/// always honoured.
pub fn effective_preferences(show: &Show, config: &Config) -> Preferences {
    let release = &config.release;
    let require_dual_audio = show
        .require_dual_audio
        .unwrap_or(release.require_dual_audio);
    let require_multi_subs = show
        .require_multi_subs
        .unwrap_or(release.require_multi_subs);
    let (groups, from_override) = match &show.groups {
        Some(groups) => (groups.clone(), true),
        None => (release.groups.clone(), false),
    };
    let tag_required = require_dual_audio || require_multi_subs;
    Preferences {
        resolution: show
            .resolution
            .clone()
            .unwrap_or_else(|| release.resolution.clone()),
        exclude_terms: release.exclude_terms.clone(),
        groups_are_allow_list: !groups.is_empty() && (from_override || !tag_required),
        groups,
        require_dual_audio,
        require_multi_subs,
        trusted_only: release.trusted_only,
    }
}

/// The titles to search and match: the show's title, then its aliases (D19, D32).
pub fn show_titles(show: &Show) -> Vec<String> {
    let mut titles = vec![show.title.clone()];
    titles.extend(show.aliases.iter().cloned());
    titles
}

/// The one request of an attempt (D19): every title, the group only when the effective list has exactly
/// one entry and acts as an allow-list, the resolution, the required tags, and a per-show
/// `search_query` in place of the titles.
pub fn search_query(show: &Show, config: &Config) -> SearchQuery {
    let prefs = effective_preferences(show, config);
    SearchQuery {
        titles: show_titles(show),
        group: (prefs.groups.len() == 1 && prefs.groups_are_allow_list)
            .then(|| prefs.groups[0].clone()),
        resolution: prefs.resolution,
        trusted_only: prefs.trusted_only,
        tag_terms: tag_terms(prefs.require_dual_audio, prefs.require_multi_subs),
        custom_terms: show.search_query.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nyaa::query::{DUAL_AUDIO_TERM, MULTI_SUBS_TERM};

    fn show() -> Show {
        let mut show = Show::new("Sousou no Frieren");
        show.aliases = vec!["Frieren".into(), "Frieren Beyond Journeys End".into()];
        show
    }

    fn config(groups: &[&str]) -> Config {
        let mut config = Config::default();
        config.release.groups = groups.iter().map(|g| g.to_string()).collect();
        config
    }

    #[test]
    fn the_global_values_apply_when_the_show_sets_none() {
        let mut c = config(&["Judas", "ToonsHub"]);
        c.release.resolution = "720p".into();
        c.release.exclude_terms = vec!["HEVC".into()];
        c.release.trusted_only = true;
        let p = effective_preferences(&show(), &c);
        assert_eq!(p.resolution, "720p");
        assert_eq!(p.exclude_terms, vec!["HEVC".to_string()]);
        assert_eq!(p.groups, vec!["Judas".to_string(), "ToonsHub".to_string()]);
        assert!(p.groups_are_allow_list && p.trusted_only);
        assert!(!p.require_dual_audio && !p.require_multi_subs);
    }

    #[test]
    fn a_per_show_value_beats_the_global_one() {
        let mut c = config(&["Judas"]);
        c.release.require_dual_audio = true;
        let mut s = show();
        s.resolution = Some("1080p".into());
        s.require_dual_audio = Some(false);
        s.require_multi_subs = Some(true);
        s.groups = Some(vec!["SubsPlease".into()]);
        let p = effective_preferences(&s, &c);
        assert_eq!(p.resolution, "1080p");
        assert!(!p.require_dual_audio && p.require_multi_subs);
        assert_eq!(p.groups, vec!["SubsPlease".to_string()]);
    }

    #[test]
    fn default_groups_stop_being_an_allow_list_when_a_tag_is_required() {
        let c = config(&["SubsPlease", "Erai-raws"]);
        let mut s = show();
        s.require_dual_audio = Some(true);
        let p = effective_preferences(&s, &c);
        assert!(
            !p.groups_are_allow_list,
            "the default groups may not publish dual audio"
        );
        assert_eq!(p.groups.len(), 2, "their order still ranks the results");

        s.groups = Some(vec!["Judas".into()]);
        assert!(
            effective_preferences(&s, &c).groups_are_allow_list,
            "a per-show list is honoured in full"
        );

        let none_required = effective_preferences(&show(), &c);
        assert!(none_required.groups_are_allow_list);
    }

    #[test]
    fn an_empty_group_list_accepts_any_group() {
        let p = effective_preferences(&show(), &config(&[]));
        assert!(!p.groups_are_allow_list && p.groups.is_empty());
    }

    #[test]
    fn the_group_enters_the_query_only_when_exactly_one_group_acts_as_an_allow_list() {
        let one = search_query(&show(), &config(&["Judas"]));
        assert_eq!(one.group.as_deref(), Some("Judas"));
        let two = search_query(&show(), &config(&["Judas", "ToonsHub"]));
        assert_eq!(two.group, None);
        let none = search_query(&show(), &config(&[]));
        assert_eq!(none.group, None);

        let mut tagged = show();
        tagged.require_multi_subs = Some(true);
        assert_eq!(
            search_query(&tagged, &config(&["Judas"])).group,
            None,
            "a default group is dropped when a tag is required"
        );
        tagged.groups = Some(vec!["Judas".into()]);
        assert_eq!(
            search_query(&tagged, &config(&["SubsPlease"]))
                .group
                .as_deref(),
            Some("Judas")
        );
    }

    #[test]
    fn the_query_carries_titles_tags_resolution_and_the_override() {
        let mut s = show();
        s.require_dual_audio = Some(true);
        s.require_multi_subs = Some(true);
        s.search_query = Some("custom words".into());
        let mut c = config(&["Judas", "ToonsHub"]);
        c.release.trusted_only = true;
        let q = search_query(&s, &c);
        assert_eq!(q.titles, show_titles(&s));
        assert_eq!(q.titles[0], "Sousou no Frieren");
        assert_eq!(q.resolution, "1080p");
        assert!(q.trusted_only);
        assert_eq!(
            q.tag_terms,
            vec![DUAL_AUDIO_TERM.to_string(), MULTI_SUBS_TERM.to_string()]
        );
        assert_eq!(q.custom_terms.as_deref(), Some("custom words"));
    }
}
