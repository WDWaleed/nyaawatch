use std::process::ExitCode;

use crate::config::Config;
use crate::paths::Paths;

use super::ConfigAction;

pub fn run(action: ConfigAction, paths: &Paths) -> ExitCode {
    let file = paths.config_file();
    match action {
        ConfigAction::Path => {
            println!("{}", file.display());
            ExitCode::SUCCESS
        }
        ConfigAction::Check => match Config::load(&file) {
            Ok(_) => {
                tracing::info!(path = %file.display(), "config check: valid");
                println!("config valid: {}", file.display());
                ExitCode::SUCCESS
            }
            Err(e) => {
                tracing::warn!(path = %file.display(), error = %e, "config check: failed");
                eprintln!("error: {e}");
                ExitCode::FAILURE
            }
        },
    }
}
