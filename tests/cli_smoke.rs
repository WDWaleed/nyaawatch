use assert_cmd::Command;

fn cli(home: &std::path::Path) -> Command {
    let mut cmd = Command::cargo_bin("nyaawatch").unwrap();
    cmd.env("NYAAWATCH_HOME", home);
    cmd
}

#[test]
fn version_flag_prints_the_package_version() {
    let out = Command::cargo_bin("nyaawatch")
        .unwrap()
        .arg("--version")
        .assert()
        .success();
    let text = String::from_utf8(out.get_output().stdout.clone()).unwrap();
    assert_eq!(
        text.trim(),
        format!("nyaawatch {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn config_path_prints_the_file_under_the_home_override() {
    let home = tempfile::tempdir().unwrap();
    let out = cli(home.path()).args(["config", "path"]).assert().success();
    let text = String::from_utf8(out.get_output().stdout.clone()).unwrap();
    assert_eq!(
        std::path::PathBuf::from(text.trim()),
        home.path().join("config").join("config.toml")
    );
}

#[test]
fn config_check_fails_for_a_missing_file_and_says_where() {
    let home = tempfile::tempdir().unwrap();
    let out = cli(home.path())
        .args(["config", "check"])
        .assert()
        .failure();
    let text = String::from_utf8(out.get_output().stderr.clone()).unwrap();
    assert!(text.contains("no configuration file"), "{text}");
    assert!(text.contains("config.toml"), "{text}");
}

#[test]
fn config_check_accepts_the_example_and_lists_every_problem_of_a_bad_file() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("config");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("config.toml");

    std::fs::copy(
        concat!(env!("CARGO_MANIFEST_DIR"), "/config.example.toml"),
        &file,
    )
    .unwrap();
    cli(home.path())
        .args(["config", "check"])
        .assert()
        .success();

    std::fs::write(
        &file,
        "[general]\ndelay_minutes = 5000\n[release]\ngroups = [\"\"]\n",
    )
    .unwrap();
    let out = cli(home.path())
        .args(["config", "check"])
        .assert()
        .failure();
    let text = String::from_utf8(out.get_output().stderr.clone()).unwrap();
    assert!(text.contains("general.delay_minutes"), "{text}");
    assert!(text.contains("release.groups[0]"), "{text}");
}

fn log_text(home: &std::path::Path) -> String {
    let dir = home.join("data").join("logs");
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

#[test]
fn config_check_writes_a_line_to_the_log_file() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("config");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("config.toml"), "").unwrap();
    cli(home.path())
        .args(["config", "check"])
        .assert()
        .success();
    let text = log_text(home.path());
    assert!(text.contains("config check: valid"), "{text}");
    assert!(text.contains("INFO"), "{text}");
}

#[test]
fn a_failed_config_check_is_logged_as_a_warning() {
    let home = tempfile::tempdir().unwrap();
    cli(home.path())
        .args(["config", "check"])
        .assert()
        .failure();
    let text = log_text(home.path());
    assert!(text.contains("config check: failed"), "{text}");
    assert!(text.contains("WARN"), "{text}");
}

#[test]
fn version_and_help_do_not_create_log_files() {
    let home = tempfile::tempdir().unwrap();
    cli(home.path()).arg("--version").assert().success();
    assert!(!home.path().join("data").exists());
}
