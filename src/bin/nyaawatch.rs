use clap::Parser;

/// Anime release watcher and auto-downloader.
#[derive(Parser)]
#[command(version, about)]
struct Cli {}

fn main() {
    Cli::parse();
}
