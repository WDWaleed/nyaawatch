use assert_cmd::Command;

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
