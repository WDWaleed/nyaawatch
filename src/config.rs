use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::paths::EnvLookup;

/// The shipped example; it is also the source of `Config::example()`.
pub const EXAMPLE_TOML: &str = include_str!("../config.example.toml");

const MAL_STATUSES: [&str; 5] = [
    "watching",
    "completed",
    "on_hold",
    "dropped",
    "plan_to_watch",
];

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error(
        "no configuration file at {}; create it with `nyaawatch init` or copy config.example.toml there",
        .path.display()
    )]
    NotFound { path: PathBuf },
    #[error("cannot read {}: {source}", .path.display())]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{0}")]
    Parse(String),
    #[error("invalid configuration:\n  {}", .0.join("\n  "))]
    Invalid(Vec<String>),
}

/// A value that must never reach a log or a debug print.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Secret {
        Secret(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_empty() {
            f.write_str("Secret(empty)")
        } else {
            f.write_str("Secret(***)")
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub general: General,
    pub download: Download,
    pub release: Release,
    pub nyaa: Nyaa,
    pub qbittorrent: Qbittorrent,
    pub mal: Mal,
    pub notify: Notify,
    pub update: Update,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct General {
    pub user_agent: String,
    pub delay_minutes: u32,
    pub retry_interval_minutes: u32,
    pub search_window_hours: u32,
    pub schedule_refresh_hours: u32,
    pub tick_budget_seconds: u32,
}

impl Default for General {
    fn default() -> General {
        General {
            user_agent: "nyaawatch/0.1 (personal use)".into(),
            delay_minutes: 20,
            retry_interval_minutes: 15,
            search_window_hours: 12,
            schedule_refresh_hours: 24,
            tick_budget_seconds: 240,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Download {
    pub root: PathBuf,
    pub category: String,
}

impl Default for Download {
    fn default() -> Download {
        Download {
            root: PathBuf::from("D:\\Anime"),
            category: "anime".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Release {
    pub groups: Vec<String>,
    pub resolution: String,
    pub exclude_terms: Vec<String>,
    pub trusted_only: bool,
    pub require_dual_audio: bool,
    pub require_multi_subs: bool,
}

impl Default for Release {
    fn default() -> Release {
        Release {
            groups: vec!["SubsPlease".into(), "Erai-raws".into()],
            resolution: "1080p".into(),
            exclude_terms: Vec::new(),
            trusted_only: false,
            require_dual_audio: false,
            require_multi_subs: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Nyaa {
    pub base_url: String,
    pub category: String,
}

impl Default for Nyaa {
    fn default() -> Nyaa {
        Nyaa {
            base_url: "https://nyaa.si".into(),
            category: "1_2".into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ClientKind {
    Qbittorrent,
    DefaultApp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Qbittorrent {
    pub client: ClientKind,
    pub url: String,
    pub username: String,
    pub password: Secret,
    pub password_env: Option<String>,
    pub exe_path: Option<PathBuf>,
    pub launch_if_needed: bool,
    pub resume_pending: bool,
    pub resume_cooldown_hours: u32,
}

impl Default for Qbittorrent {
    fn default() -> Qbittorrent {
        Qbittorrent {
            client: ClientKind::Qbittorrent,
            url: "http://127.0.0.1:8080".into(),
            username: "admin".into(),
            password: Secret::default(),
            password_env: Some("NYAAWATCH_QBIT_PASSWORD".into()),
            exe_path: Some(PathBuf::from(
                "C:\\Program Files\\qBittorrent\\qbittorrent.exe",
            )),
            launch_if_needed: true,
            resume_pending: true,
            resume_cooldown_hours: 6,
        }
    }
}

impl Qbittorrent {
    /// The variable named by `password_env` wins over the file; `None` means "no password".
    pub fn password(&self, env: EnvLookup) -> Option<String> {
        let from_env = self
            .password_env
            .as_deref()
            .and_then(env)
            .filter(|v| !v.is_empty());
        from_env.or_else(|| (!self.password.is_empty()).then(|| self.password.expose().to_string()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Mal {
    pub username: String,
    pub client_id: String,
    pub client_id_env: Option<String>,
    pub statuses: Vec<String>,
}

impl Default for Mal {
    fn default() -> Mal {
        Mal {
            username: "your_mal_username".into(),
            client_id: String::new(),
            client_id_env: Some("NYAAWATCH_MAL_CLIENT_ID".into()),
            statuses: vec!["watching".into(), "plan_to_watch".into()],
        }
    }
}

impl Mal {
    /// The variable named by `client_id_env` wins over the file; the id is not a secret but is never logged.
    pub fn client_id(&self, env: EnvLookup) -> Option<String> {
        let from_env = self
            .client_id_env
            .as_deref()
            .and_then(env)
            .filter(|v| !v.is_empty());
        from_env.or_else(|| (!self.client_id.is_empty()).then(|| self.client_id.clone()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Notify {
    pub toast: bool,
    pub ntfy: Ntfy,
}

impl Default for Notify {
    fn default() -> Notify {
        Notify {
            toast: true,
            ntfy: Ntfy::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Ntfy {
    pub enabled: bool,
    pub server: String,
    pub topic: Secret,
}

impl Default for Ntfy {
    fn default() -> Ntfy {
        Ntfy {
            enabled: false,
            server: "https://ntfy.sh".into(),
            topic: Secret::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Update {
    pub enabled: bool,
    pub check_interval_hours: u32,
    pub repo: Option<String>,
    pub api_base: String,
}

impl Default for Update {
    fn default() -> Update {
        Update {
            enabled: true,
            check_interval_hours: 24,
            repo: None,
            api_base: "https://api.github.com".into(),
        }
    }
}

fn is_http_url(value: &str) -> bool {
    let rest = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"));
    matches!(rest, Some(r) if !r.is_empty() && !r.contains(char::is_whitespace))
}

fn is_repo_name(value: &str) -> bool {
    let mut parts = value.split('/');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(owner), Some(name), None) => [owner, name]
            .iter()
            .all(|p| !p.is_empty() && !p.contains(char::is_whitespace)),
        _ => false,
    }
}

struct Problems(Vec<String>);

impl Problems {
    fn add(&mut self, path: &str, message: impl fmt::Display) {
        self.0.push(format!("{path}: {message}"));
    }

    fn range(&mut self, path: &str, value: u32, min: u32, max: u32, note: &str) {
        if value < min || value > max {
            let note = if note.is_empty() {
                String::new()
            } else {
                format!(" ({note})")
            };
            self.add(
                path,
                format!("must be between {min} and {max}{note}, is {value}"),
            );
        }
    }

    fn not_blank(&mut self, path: &str, value: &str) {
        if value.trim().is_empty() {
            self.add(path, "must not be empty");
        }
    }

    fn url(&mut self, path: &str, value: &str) {
        if !is_http_url(value) {
            self.add(
                path,
                format!("must be an http:// or https:// address, is \"{value}\""),
            );
        }
    }
}

impl Config {
    /// The values of `config.example.toml`, which must equal the built-in defaults.
    pub fn example() -> Config {
        Config::from_toml_str(EXAMPLE_TOML).expect("config.example.toml is valid")
    }

    /// Parses and validates; every semantic problem is reported with its field path.
    pub fn from_toml_str(text: &str) -> Result<Config, ConfigError> {
        let config: Config = toml::from_str(text).map_err(|e| ConfigError::Parse(e.to_string()))?;
        config.validate()?;
        Ok(config)
    }

    pub fn load(path: &Path) -> Result<Config, ConfigError> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(ConfigError::NotFound {
                    path: path.to_path_buf(),
                });
            }
            Err(source) => {
                return Err(ConfigError::Read {
                    path: path.to_path_buf(),
                    source,
                });
            }
        };
        Config::from_toml_str(&text).map_err(|e| match e {
            ConfigError::Parse(message) => ConfigError::Parse(format!(
                "{} is not valid TOML for nyaawatch:\n{message}",
                path.display()
            )),
            other => other,
        })
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        let mut p = Problems(Vec::new());

        let g = &self.general;
        p.not_blank("general.user_agent", &g.user_agent);
        p.range("general.delay_minutes", g.delay_minutes, 0, 1440, "");
        p.range(
            "general.retry_interval_minutes",
            g.retry_interval_minutes,
            2,
            1440,
            "the 60 s tolerance of D7 needs at least 2",
        );
        p.range(
            "general.search_window_hours",
            g.search_window_hours,
            1,
            168,
            "",
        );
        p.range(
            "general.schedule_refresh_hours",
            g.schedule_refresh_hours,
            1,
            720,
            "",
        );
        p.range(
            "general.tick_budget_seconds",
            g.tick_budget_seconds,
            60,
            290,
            "it must stay below the 300 s watchdog",
        );

        if self.download.root.as_os_str().is_empty() {
            p.add("download.root", "must not be empty");
        }
        p.not_blank("download.category", &self.download.category);

        let r = &self.release;
        for (i, group) in r.groups.iter().enumerate() {
            p.not_blank(&format!("release.groups[{i}]"), group);
        }
        p.not_blank("release.resolution", &r.resolution);
        if r.resolution.contains(char::is_whitespace) {
            p.add("release.resolution", "must not contain spaces");
        }
        for (i, term) in r.exclude_terms.iter().enumerate() {
            p.not_blank(&format!("release.exclude_terms[{i}]"), term);
        }

        p.url("nyaa.base_url", &self.nyaa.base_url);
        p.not_blank("nyaa.category", &self.nyaa.category);

        let q = &self.qbittorrent;
        p.url("qbittorrent.url", &q.url);
        if q.password_env
            .as_deref()
            .is_some_and(|v| v.trim().is_empty())
        {
            p.add(
                "qbittorrent.password_env",
                "must not be empty (remove the key instead)",
            );
        }
        if q.exe_path
            .as_ref()
            .is_some_and(|v| v.as_os_str().is_empty())
        {
            p.add(
                "qbittorrent.exe_path",
                "must not be empty (remove the key instead)",
            );
        }
        p.range(
            "qbittorrent.resume_cooldown_hours",
            q.resume_cooldown_hours,
            1,
            168,
            "",
        );

        let m = &self.mal;
        if m.client_id_env
            .as_deref()
            .is_some_and(|v| v.trim().is_empty())
        {
            p.add(
                "mal.client_id_env",
                "must not be empty (remove the key instead)",
            );
        }
        for (i, status) in m.statuses.iter().enumerate() {
            if !MAL_STATUSES.contains(&status.as_str()) {
                p.add(
                    &format!("mal.statuses[{i}]"),
                    format!(
                        "unknown status \"{status}\" (one of {})",
                        MAL_STATUSES.join(", ")
                    ),
                );
            }
        }

        let n = &self.notify.ntfy;
        if n.enabled {
            p.url("notify.ntfy.server", &n.server);
            if n.topic.expose().trim().is_empty() {
                p.add(
                    "notify.ntfy.topic",
                    "must not be empty while ntfy is enabled",
                );
            }
        }

        let u = &self.update;
        p.range(
            "update.check_interval_hours",
            u.check_interval_hours,
            1,
            720,
            "",
        );
        p.url("update.api_base", &u.api_base);
        if let Some(repo) = &u.repo
            && !is_repo_name(repo)
        {
            p.add(
                "update.repo",
                format!("must look like owner/name, is \"{repo}\""),
            );
        }

        if p.0.is_empty() {
            Ok(())
        } else {
            Err(ConfigError::Invalid(p.0))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn problems(text: &str) -> Vec<String> {
        match Config::from_toml_str(text) {
            Err(ConfigError::Invalid(p)) => p,
            other => panic!("expected invalid configuration, got {other:?}"),
        }
    }

    #[test]
    fn example_file_parses_validates_and_equals_the_defaults() {
        let example = Config::example();
        assert_eq!(example, Config::default());
        example.validate().unwrap();
    }

    #[test]
    fn an_empty_file_gives_the_defaults() {
        assert_eq!(Config::from_toml_str("").unwrap(), Config::default());
    }

    #[test]
    fn a_partial_file_fills_the_rest_with_defaults() {
        let c = Config::from_toml_str(
            "[release]\ngroups = [\"Judas\"]\n[general]\ndelay_minutes = 5\n",
        )
        .unwrap();
        assert_eq!(c.release.groups, vec!["Judas".to_string()]);
        assert_eq!(c.general.delay_minutes, 5);
        assert_eq!(c.release.resolution, "1080p");
        assert_eq!(c.general.retry_interval_minutes, 15);
    }

    #[test]
    fn a_negative_delay_is_rejected_and_names_the_key() {
        let err = Config::from_toml_str("[general]\ndelay_minutes = -5\n").unwrap_err();
        assert!(matches!(err, ConfigError::Parse(_)));
        assert!(err.to_string().contains("delay_minutes"), "{err}");
    }

    #[test]
    fn empty_group_entries_are_reported_with_their_index() {
        let p = problems("[release]\ngroups = [\"Judas\", \"  \", \"\"]\n");
        assert!(
            p.iter().any(|m| m.starts_with("release.groups[1]:")),
            "{p:?}"
        );
        assert!(
            p.iter().any(|m| m.starts_with("release.groups[2]:")),
            "{p:?}"
        );
        assert_eq!(p.len(), 2);
    }

    #[test]
    fn out_of_range_numbers_name_the_field() {
        let p = problems(
            "[general]\ndelay_minutes = 5000\nretry_interval_minutes = 1\ntick_budget_seconds = 300\nsearch_window_hours = 0\n",
        );
        for key in [
            "general.delay_minutes",
            "general.retry_interval_minutes",
            "general.tick_budget_seconds",
            "general.search_window_hours",
        ] {
            assert!(
                p.iter().any(|m| m.starts_with(&format!("{key}:"))),
                "{key} in {p:?}"
            );
        }
    }

    #[test]
    fn unknown_keys_are_an_error_so_typos_show_up() {
        let err = Config::from_toml_str("[general]\ndelay_minute = 5\n").unwrap_err();
        assert!(matches!(err, ConfigError::Parse(_)));
        assert!(err.to_string().contains("delay_minute"), "{err}");
        assert!(Config::from_toml_str("[nope]\nx = 1\n").is_err());
    }

    #[test]
    fn urls_statuses_repo_and_ntfy_are_checked() {
        let p = problems(
            "[nyaa]\nbase_url = \"nyaa.si\"\n[qbittorrent]\nurl = \"ftp://x\"\n[mal]\nstatuses = [\"watching\", \"nope\"]\n[update]\nrepo = \"just-a-name\"\napi_base = \"\"\n[notify.ntfy]\nenabled = true\ntopic = \"\"\n",
        );
        for key in [
            "nyaa.base_url",
            "qbittorrent.url",
            "mal.statuses[1]",
            "update.repo",
            "update.api_base",
            "notify.ntfy.topic",
        ] {
            assert!(
                p.iter().any(|m| m.starts_with(&format!("{key}:"))),
                "{key} in {p:?}"
            );
        }
    }

    #[test]
    fn a_disabled_ntfy_needs_no_topic() {
        Config::from_toml_str("[notify.ntfy]\nenabled = false\ntopic = \"\"\n").unwrap();
    }

    #[test]
    fn the_client_kind_uses_kebab_case() {
        let c = Config::from_toml_str("[qbittorrent]\nclient = \"default-app\"\n").unwrap();
        assert_eq!(c.qbittorrent.client, ClientKind::DefaultApp);
        assert!(Config::from_toml_str("[qbittorrent]\nclient = \"other\"\n").is_err());
    }

    #[test]
    fn the_password_env_var_wins_over_the_file_and_is_optional() {
        let mut q = Qbittorrent {
            password: Secret::new("from-file"),
            ..Qbittorrent::default()
        };
        let with_env =
            |name: &str| (name == "NYAAWATCH_QBIT_PASSWORD").then(|| "from-env".to_string());
        let without_env = |_: &str| None;
        let empty_env = |_: &str| Some(String::new());
        assert_eq!(q.password(&with_env).as_deref(), Some("from-env"));
        assert_eq!(q.password(&without_env).as_deref(), Some("from-file"));
        assert_eq!(q.password(&empty_env).as_deref(), Some("from-file"));
        q.password = Secret::default();
        assert_eq!(q.password(&without_env), None);
        q.password_env = None;
        assert_eq!(q.password(&with_env), None);
    }

    #[test]
    fn the_client_id_comes_from_the_named_variable_or_the_file() {
        let mut m = Mal::default();
        let with_env = |name: &str| (name == "NYAAWATCH_MAL_CLIENT_ID").then(|| "abc".to_string());
        let without_env = |_: &str| None;
        assert_eq!(m.client_id(&with_env).as_deref(), Some("abc"));
        assert_eq!(m.client_id(&without_env), None);
        m.client_id = "in-file".into();
        assert_eq!(m.client_id(&without_env).as_deref(), Some("in-file"));
        assert_eq!(m.client_id(&with_env).as_deref(), Some("abc"));
    }

    #[test]
    fn secrets_never_appear_in_debug_output() {
        let mut c = Config::default();
        c.qbittorrent.password = Secret::new("hunter2");
        c.notify.ntfy.topic = Secret::new("topic-xyz");
        let shown = format!("{c:?}");
        assert!(
            !shown.contains("hunter2") && !shown.contains("topic-xyz"),
            "{shown}"
        );
        assert!(shown.contains("Secret(***)"));
    }

    #[test]
    fn load_reports_a_missing_file_and_reads_a_real_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        assert!(matches!(
            Config::load(&path),
            Err(ConfigError::NotFound { .. })
        ));
        std::fs::write(&path, "[general]\ndelay_minutes = 7\n").unwrap();
        assert_eq!(Config::load(&path).unwrap().general.delay_minutes, 7);
        std::fs::write(&path, "[general\n").unwrap();
        let err = Config::load(&path).unwrap_err();
        assert!(err.to_string().contains("config.toml"), "{err}");
    }
}
