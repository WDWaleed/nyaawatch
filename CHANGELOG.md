# Changelog

All notable changes to this project are recorded in this file. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Added

- Project scaffolding with a command-line binary and a headless tick binary.
- Configuration file (`config.toml`) with defaults, validation that names the offending field, and the `config path` and `config check` commands.
- Local state database with schema migrations for shows, episodes and settings.
- Daily log files in the data folder (14 kept).
- MyAnimeList list reader (official API, a Client ID is enough for a public list), with friendly errors and polite request pacing.
- AniList schedule lookup and title search, paced to AniList's limit and respectful of rate-limit replies.
- Automatic episode schedule: due times with a per-show delay, a bounded and fair refresh of stale schedules, and manual weekly schedules that follow clock changes.
