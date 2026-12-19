#![cfg(test)]

use super::*;
use codex_tui::DaemonUpdateSource;
use predicates::str::contains;
use pretty_assertions::assert_eq;
use std::os::unix::fs::PermissionsExt;

#[test]
fn package_update_runs_outside_the_project_without_updating_the_daemon() -> anyhow::Result<()> {
    const CHILD: &str = "CODEX_TEST_PACKAGE_UPDATE_CHILD";
    if std::env::var_os(CHILD).is_some() {
        return run_update_action(UpdateAction::PnpmGlobalLatest, /*cli_executable*/ None);
    }

    let project = tempfile::tempdir()?;
    let bin = tempfile::tempdir()?;
    codex_utils_cargo_bin::write_executable(
        &bin.path().join("pnpm"),
        "#!/bin/sh\npwd -P > \"$0.cwd\"\n",
    )?;
    let mut command = assert_cmd::Command::new(std::env::current_exe()?);
    command
        .args([
            "--exact",
            "daemon_update_tests::package_update_runs_outside_the_project_without_updating_the_daemon",
        ])
        .current_dir(project.path())
        .env_clear()
        .env("CODEX_HOME", project.path().join("missing"))
        .env("TMPDIR", project.path())
        .env("PATH", bin.path())
        .env(CHILD, "1")
        .arg("--nocapture");
    command.assert().success();
    command.env("CODEX_HOME", project.path()).assert().success();

    let cwd = std::fs::read_to_string(bin.path().join("pnpm.cwd"))?;
    assert!(!std::path::Path::new(cwd.trim_end()).starts_with(project.path().canonicalize()?));

    let root = project.path().join("packages/app-server-daemon");
    let release = "1.0.0-aarch64-apple-darwin";
    let selected = root.join("releases").join(release);
    std::fs::create_dir_all(selected.join("bin"))?;
    std::fs::write(selected.join("bin/codex"), "")?;
    std::os::unix::fs::symlink(selected, root.join("current"))?;
    std::fs::write(root.join("auto-update-version"), release)?;
    let state = project.path().join("app-server-daemon");
    std::fs::create_dir_all(&state)?;
    let settings = state.join("settings.json");
    std::fs::write(&settings, "{invalid")?;
    std::fs::write(project.path().join("config.toml"), "[invalid")?;

    // Invalid legacy daemon settings cannot affect an ordinary package update.
    // No managed package is rewritten, contacted, restarted or installed.
    command
        .assert()
        .success()
        .stdout(contains("Update ran successfully"))
        .stderr(predicates::str::is_empty());
    assert_eq!(std::fs::read_to_string(settings)?, "{invalid");
    assert_eq!(
        std::fs::read_to_string(root.join("auto-update-version"))?,
        release
    );
    assert_eq!(std::fs::read_link(root.join("current"))?, selected);
    Ok(())
}

#[test]
fn daemon_handoff_uses_selected_executable_and_propagates_failure() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let executable = dir.path().join("launching CLI");
    let receipt = dir.path().join("launching CLI.args");
    codex_utils_cargo_bin::write_executable(
        &executable,
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\n",
    )?;
    std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(/*mode*/ 0o700))?;
    for (source, expected) in [
        (
            DaemonUpdateSource::PublicStable,
            "app-server\ndaemon\nupdate\n",
        ),
        (
            DaemonUpdateSource::ThisCli,
            "app-server\ndaemon\nupdate\n--from-cli\n--yes\n",
        ),
    ] {
        run_update_action(UpdateAction::Daemon(source), Some(&executable))?;
        assert_eq!(std::fs::read_to_string(&receipt)?, expected);
    }
    codex_utils_cargo_bin::write_executable(&executable, "#!/bin/sh\nexit 7\n")?;
    let error = run_update_action(
        UpdateAction::Daemon(DaemonUpdateSource::ThisCli),
        Some(&executable),
    )
    .unwrap_err();
    assert!(error.to_string().contains("Daemon update failed"));
    Ok(())
}
