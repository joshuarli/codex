//! A rejected legacy command must leave a selected daemon package alone.

use anyhow::Result;
use predicates::str::contains;
use pretty_assertions::assert_eq;

#[test]
fn legacy_package_cannot_be_replaced_by_retired_cli_commands() -> Result<()> {
    let home = tempfile::tempdir()?;
    let codex = codex_utils_cargo_bin::cargo_bin("codex")?;
    let packages = home.path().join("packages/app-server-daemon");
    let selected = packages.join("current");
    std::fs::create_dir_all(selected.join("bin"))?;
    let old_bytes = b"existing daemon package bytes";
    std::fs::write(selected.join("bin/codex"), old_bytes)?;
    std::fs::write(packages.join("auto-update-version"), "legacy-package")?;
    for args in [
        &["start"][..],
        &["restart"][..],
        &["bootstrap"][..],
        &["update", "--from-cli", "--yes"][..],
        &["pid-update-loop"][..],
    ] {
        assert_cmd::Command::new(&codex)
            .current_dir(home.path())
            .env("CODEX_HOME", home.path())
            .args(["app-server", "daemon"])
            .args(args)
            .assert()
            .failure()
            .stderr(contains("does not start or modify"));
        assert_eq!(std::fs::read(selected.join("bin/codex"))?, old_bytes);
        assert_eq!(
            std::fs::read_to_string(packages.join("auto-update-version"))?,
            "legacy-package"
        );
        assert!(!home.path().join("app-server-daemon").exists());
    }
    Ok(())
}
