use std::path::{Path, PathBuf};

use directories::ProjectDirs;

/// Environment variable that moves both roots (tests, portable use).
pub const HOME_ENV: &str = "NYAAWATCH_HOME";

/// Looks up an environment variable; tests pass a fake instead of touching the process.
pub type EnvLookup<'a> = &'a dyn Fn(&str) -> Option<String>;

/// Reads the real process environment; an empty value counts as unset.
pub fn process_env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

#[derive(Debug, thiserror::Error)]
pub enum PathsError {
    #[error("cannot determine the user profile folders; set {HOME_ENV} to a writable folder")]
    NoHome,
}

/// The two roots of D4: configuration (roaming) and data plus logs (local).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
}

impl Paths {
    /// `NYAAWATCH_HOME` overrides both roots; otherwise the profile folders are used.
    pub fn resolve(env: EnvLookup) -> Result<Paths, PathsError> {
        if let Some(home) = env(HOME_ENV).filter(|h| !h.trim().is_empty()) {
            return Ok(Paths::under(Path::new(&home)));
        }
        let dirs = ProjectDirs::from("", "", "nyaawatch").ok_or(PathsError::NoHome)?;
        Ok(Paths {
            config_dir: dirs.config_dir().to_path_buf(),
            data_dir: dirs.data_local_dir().to_path_buf(),
        })
    }

    pub fn under(home: &Path) -> Paths {
        Paths {
            config_dir: home.join("config"),
            data_dir: home.join("data"),
        }
    }

    pub fn config_file(&self) -> PathBuf {
        self.config_dir.join("config.toml")
    }

    pub fn state_db(&self) -> PathBuf {
        self.data_dir.join("state.db")
    }

    pub fn lock_file(&self) -> PathBuf {
        self.data_dir.join("tick.lock")
    }

    pub fn log_dir(&self) -> PathBuf {
        self.data_dir.join("logs")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_env(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn home_override_moves_both_roots() {
        let env = |name: &str| (name == HOME_ENV).then(|| "X:/portable".to_string());
        let paths = Paths::resolve(&env).unwrap();
        assert_eq!(paths.config_dir, Path::new("X:/portable").join("config"));
        assert_eq!(paths.data_dir, Path::new("X:/portable").join("data"));
        assert_eq!(
            paths.state_db(),
            Path::new("X:/portable").join("data").join("state.db")
        );
        assert_eq!(
            paths.log_dir(),
            Path::new("X:/portable").join("data").join("logs")
        );
        assert_eq!(
            paths.lock_file(),
            Path::new("X:/portable").join("data").join("tick.lock")
        );
        assert_eq!(
            paths.config_file(),
            Path::new("X:/portable").join("config").join("config.toml")
        );
    }

    #[test]
    fn blank_override_is_ignored() {
        let env = |name: &str| (name == HOME_ENV).then(|| "   ".to_string());
        let blank = Paths::resolve(&env).unwrap();
        assert_eq!(blank, Paths::resolve(&no_env).unwrap());
    }

    #[cfg(windows)]
    #[test]
    fn default_roots_follow_d4() {
        let paths = Paths::resolve(&no_env).unwrap();
        assert!(
            paths
                .config_dir
                .ends_with(Path::new("nyaawatch").join("config")),
            "{:?}",
            paths.config_dir
        );
        assert!(
            paths
                .data_dir
                .ends_with(Path::new("nyaawatch").join("data")),
            "{:?}",
            paths.data_dir
        );
        let roaming = std::env::var("APPDATA").unwrap();
        let local = std::env::var("LOCALAPPDATA").unwrap();
        assert!(paths.config_dir.starts_with(roaming));
        assert!(paths.data_dir.starts_with(local));
    }
}
