//! nyaawatch: anime release watcher and auto-downloader.

pub mod cli;
pub mod clock;
pub mod config;
pub mod deadline;
pub mod engine;
pub mod error;
pub mod http;
pub mod lock;
pub mod logging;
pub mod nyaa;
pub mod paths;
pub mod providers;
pub mod store;
