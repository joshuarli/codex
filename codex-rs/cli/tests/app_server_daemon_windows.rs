#![cfg(windows)]

//! Retirement still applies to the old Windows package installation path.

use anyhow::Result;
use predicates::str::contains;

#[test]
fn windows_cli_rejects_retired_daemon_launcher() -> Result<()> {
    let home = tempfile::tempdir()?;
    let codex = codex_utils_cargo_bin::cargo_bin("codex")?;
    assert_cmd::Command::new(codex)
        .current_dir(home.path())
        .env("CODEX_HOME", home.path())
        .args(["app-server", "daemon", "start"])
        .assert()
        .failure()
        .stderr(contains("does not start or modify"));
    assert!(!home.path().join("app-server-daemon").exists());
    Ok(())
}
