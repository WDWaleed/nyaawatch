use std::time::Duration;

use tracing_subscriber::filter::LevelFilter;

fn log_text(dir: &std::path::Path) -> String {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Setting a global subscriber works once per process, so this file holds a single test.
#[test]
fn the_logger_writes_a_daily_file_and_a_second_setup_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let logs = dir.path().join("data").join("logs");
    let guard = nyaawatch::logging::init(&logs, None).unwrap();
    tracing::info!("first line at info");
    tracing::debug!("hidden at the default level");
    assert!(matches!(
        nyaawatch::logging::init(&logs, Some(LevelFilter::WARN)),
        Err(nyaawatch::logging::LogError::AlreadySet)
    ));
    drop(guard);
    std::thread::sleep(Duration::from_millis(100));

    let files: Vec<_> = std::fs::read_dir(&logs)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    assert!(
        files[0].starts_with("nyaawatch.") && files[0].ends_with(".log"),
        "{files:?}"
    );
    let text = log_text(&logs);
    assert!(text.contains("first line at info"), "{text}");
    assert!(text.contains("INFO"), "{text}");
    assert!(!text.contains("hidden at the default level"), "{text}");
}
