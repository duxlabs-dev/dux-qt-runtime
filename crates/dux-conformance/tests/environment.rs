//! Separate processes let us change the environment without racing the other tests.
#![cfg(target_os = "linux")]
use std::process::Command;

#[test]
fn mixed_locale_and_local_request() {
    let output = Command::new(env!("CARGO_BIN_EXE_dux-conformance"))
        .args(["--one", concat!(env!("CARGO_MANIFEST_DIR"), "/tests/environment.qml")])
        .env_remove("LC_ALL")
        .env("LANG", "en_US.UTF-8")
        .env("LC_MESSAGES", "en_US.UTF-8")
        .env("LC_TIME", "fr_FR.UTF-8")
        .env("LC_NUMERIC", "de_DE.UTF-8")
        .env("QML_XHR_ALLOW_FILE_READ", "1")
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "en_US 1 lundi ,\nlundi 2024 1.234,5\nMonday 2024\n200 true\n"
    );
}
