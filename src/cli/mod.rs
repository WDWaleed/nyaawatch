mod config_cmd;

use std::process::ExitCode;

use clap::{Parser, Subcommand};

use crate::paths::{Paths, process_env};

/// Anime release watcher and auto-downloader.
#[derive(Parser)]
#[command(version, about, arg_required_else_help = true)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Locate and validate the configuration file
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
}

#[derive(Subcommand)]
enum ConfigAction {
    /// Print the path of config.toml
    Path,
    /// Load config.toml and report every problem in it
    Check,
}

pub fn run() -> ExitCode {
    let cli = Cli::parse();
    let paths = match Paths::resolve(&process_env) {
        Ok(paths) => paths,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    match cli.command {
        Command::Config { action } => config_cmd::run(action, &paths),
    }
}
