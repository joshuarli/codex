//! Exercises the embedded startup and resume/fork pickers with Cargo's CLI executable.

use anyhow::Context as _;
use anyhow::Result;
use anyhow::ensure;
use pretty_assertions::assert_eq;
use std::collections::VecDeque;
use std::fs;
use std::process::Command;
use std::time::Duration;

const LEGACY_RESUME_TOKEN: &str = "test-legacy-pane-token-0123456789";

#[cfg(target_os = "linux")]
fn check_terminal_resume_procfs(
    pid: u32,
    executable: &std::path::Path,
    cwd: &std::path::Path,
    token: &str,
) -> Result<()> {
    let proc = std::path::PathBuf::from(format!("/proc/{pid}"));
    assert_eq!(fs::read_link(proc.join("exe"))?, executable.canonicalize()?);
    assert_eq!(fs::read_link(proc.join("cwd"))?, cwd.canonicalize()?);
    let environment = fs::read(proc.join("environ"))?;
    // Check the full mask, including the first and last bytes of each value.
    // A similarly named variable must survive the exact-key match.
    for (key, value) in [
        ("OSC7577_TOKEN", "*".repeat(token.len())),
        (
            "PROGRAM_RESUME_TOKEN",
            "*".repeat(LEGACY_RESUME_TOKEN.len()),
        ),
        ("OSC7577_TOKEN_CONTROL", "unchanged".to_string()),
    ] {
        let expected = format!("{key}={value}");
        ensure!(
            environment
                .split(|byte| *byte == 0)
                .any(|entry| entry == expected.as_bytes()),
            "unexpected procfs value for {key}"
        );
    }
    Ok(())
}

#[tokio::test]
#[cfg(unix)]
async fn normal_tui_uses_embedded_server_even_with_legacy_daemon_package() -> Result<()> {
    daemon_startup("start").await
}

#[tokio::test]
#[cfg(unix)]
async fn terminal_resume_reports_the_native_executable_and_clears_on_quit() -> Result<()> {
    daemon_startup("restore").await
}

#[tokio::test]
#[cfg(unix)]
async fn signed_out_custom_oss_provider_uses_embedded_mode() -> Result<()> {
    daemon_startup("oss-custom-cli").await
}

#[tokio::test]
#[cfg(unix)]
async fn signed_out_configured_oss_provider_skips_daemon_auto_start() -> Result<()> {
    daemon_startup("oss-custom-config").await
}

#[tokio::test]
#[cfg(unix)]
async fn agents_defers_launch_directory_trust_until_starting_a_task() -> Result<()> {
    daemon_startup("agents-untrusted").await
}

#[tokio::test]
async fn daemon_exclusion_survives_resume_picker() -> Result<()> {
    daemon_startup("resume").await
}

#[tokio::test]
async fn missing_resume_prints_the_migration_hint_once_before_the_error() -> Result<()> {
    daemon_startup("missing-resume").await
}

#[tokio::test]
async fn database_recovery_prints_the_migration_hint_once_before_the_error() -> Result<()> {
    daemon_startup("db-recovery").await
}

#[tokio::test]
async fn add_dir_failure_prints_the_migration_hint_once_before_exiting() -> Result<()> {
    daemon_startup("invalid-add-dir").await
}

#[tokio::test]
async fn resume_picker_escape_preserves_approve_for_me() -> Result<()> {
    daemon_startup("resume-fresh").await
}

#[tokio::test]
async fn daemon_exclusion_survives_fork_picker() -> Result<()> {
    daemon_startup("fork").await
}

#[tokio::test]
async fn embedded_default_preserves_bedrock_onboarding() -> Result<()> {
    daemon_startup("bedrock").await
}

#[tokio::test]
#[cfg(windows)]
async fn elevated_local_tui_uses_embedded_without_starting_daemon() -> Result<()> {
    if !codex_app_server_daemon::is_elevated()? {
        eprintln!("requires an elevated Windows runner");
        return Ok(());
    }
    for command in ["elevated", "elevated-resume", "elevated-fork"] {
        daemon_startup(command).await?;
    }
    let codex = codex_utils_cargo_bin::cargo_bin("codex")?;
    let home = tempfile::tempdir()?;
    for operation in ["start", "restart"] {
        let output = Command::new(&codex)
            .env("CODEX_HOME", home.path())
            .args(["app-server", "daemon", operation])
            .output()?;
        ensure!(
            !output.status.success(),
            "{operation} must reject the retired launcher"
        );
        ensure!(
            String::from_utf8_lossy(&output.stderr).contains("does not start or modify"),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    ensure!(!home.path().join("app-server-daemon").exists());
    Ok(())
}

#[tokio::test]
#[cfg(windows)]
async fn restrictive_launcher_uses_embedded_if_daemon_cannot_start() -> Result<()> {
    const CHILD: &str = "CODEX_TEST_RESTRICTIVE_DAEMON_START";
    if std::env::var_os(CHILD).is_some() {
        // The PTY creates its own breakaway-permitted job. Add Cargo's
        // restriction *inside* the PTY so it is the CLI's innermost job.
        let job = codex_utils_pty::JobObject::create_without_breakaway()?;
        let codex = codex_utils_cargo_bin::cargo_bin("codex")?;
        let mut command = tokio::process::Command::new(codex);
        command
            .arg("--no-alt-screen")
            .stdin(std::process::Stdio::inherit())
            .stdout(std::process::Stdio::inherit())
            .stderr(std::process::Stdio::inherit())
            // This interactive CLI must inherit the PTY console rather than use
            // the background helper's CREATE_NO_WINDOW launch policy.
            .creation_flags(windows_sys::Win32::System::Threading::CREATE_SUSPENDED)
            .kill_on_drop(true);
        let mut child = command.spawn()?;
        ensure!(
            job.assign_and_resume_process(child.id().context("missing CLI pid")?)?
                .is_some(),
            "CLI job assignment failed"
        );
        let status = child.wait().await?;
        ensure!(status.success(), "CLI exited: {status}");
        return Ok(());
    }
    daemon_startup("restrictive-job").await
}

async fn daemon_startup(command: &str) -> Result<()> {
    // The terminal matcher strips whitespace from the rendered model name.
    const MODEL_LABEL: &str = "GPT-5.6Terra";

    #[cfg(windows)]
    let elevated = codex_app_server_daemon::is_elevated()?;
    #[cfg(not(windows))]
    let elevated = false;
    let elevated_launch = command.starts_with("elevated");
    let custom_oss = command.starts_with("oss-custom-");
    let codex = codex_utils_cargo_bin::cargo_bin("codex")?.canonicalize()?;
    let workspace = tempfile::tempdir()?;
    let workspace_path = workspace.path().canonicalize()?;
    #[cfg(unix)]
    let home = tempfile::Builder::new().tempdir_in("/tmp")?;
    #[cfg(not(unix))]
    let home = tempfile::tempdir()?;
    // Keep cold Rosetta translation outside the timed startup assertions.
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    anyhow::ensure!(
        Command::new(&codex)
            .env("CODEX_HOME", home.path())
            .arg("--version")
            .output()?
            .status
            .success(),
        "failed to prepare CLI test executable"
    );
    let bedrock_onboarding = command == "bedrock";
    fs::write(
        home.path().join("config.toml"),
        format!(
            "{}\n\
         cli_auth_credentials_store = \"file\"\n\
         suppress_unstable_features_warning = true\nanalytics.enabled = false\n\
         windows.sandbox = \"unelevated\"\n\
         tui.disable_paste_burst = true\n\
         {}\n\
         notice.model_migrations.\"gpt-5.6-terra\" = \"gpt-6-sol\"\n\
         [projects.{}]\n{}\n",
            if command == "oss-custom-config" {
                "oss_provider = 'local'"
            } else {
                "model = \"gpt-5.6-terra\""
            },
            if custom_oss {
                "tui.status_line=['provider']\n\
                 model_providers.local.name = 'Local'\n\
                 model_providers.local.base_url = 'http://127.0.0.1:9/v1'\n\
                 model_providers.local.requires_openai_auth = false"
                    .to_string()
            } else if command == "restore" {
                // Bazel may stage the native executable inside the default temporary write grant.
                "default_permissions=\":read-only\"\ntui.status_line=[\"model\",\"thread-id\",\"thread-name\"]".to_string()
            } else if matches!(command, "start" | "resume-fresh") {
                "tui.status_line = ['model', 'thread-id']".to_string()
            } else if bedrock_onboarding {
                "features.gcp_setup_wizard=false\nfeatures.gateway_setup_wizard=false".to_string()
            } else {
                String::new()
            },
            serde_json::to_string(&workspace_path)?,
            if command == "agents-untrusted" {
                "trust_level = \"untrusted\""
            } else {
                "trust_level = \"trusted\""
            },
        ),
    )?;
    if !bedrock_onboarding && !custom_oss {
        fs::write(
            home.path().join("auth.json"),
            r#"{"OPENAI_API_KEY":"daemon-startup-test","tokens":null,"last_refresh":null}"#,
        )?;
    }
    let mut env = std::env::vars().collect::<std::collections::HashMap<_, _>>();
    for key in [
        "CODEX_EXEC_SERVER_URL",
        "CODEX_OSS_BASE_URL",
        "CODEX_OSS_PORT",
        "CODEX_ACCESS_TOKEN",
        "CODEX_API_KEY",
        "OPENAI_API_KEY",
        "OPENAI_FEDERATION_RULE_ID",
        "OPENAI_IDENTITY_TOKEN_FILE",
        "OPENAI_WORKLOAD_IDENTITY_CONTEXT",
    ] {
        env.remove(key);
    }
    // Keep the restore case on the default home, including a symlinked ~/.codex.
    #[cfg(unix)]
    let user_home = tempfile::tempdir()?;
    #[cfg(unix)]
    if command == "restore" {
        std::os::unix::fs::symlink(home.path(), user_home.path().join(".codex"))?;
        env.insert("HOME".into(), user_home.path().display().to_string());
        // A project first on PATH must not redirect the absolute resume command.
        let path = env.entry("PATH".into()).or_default();
        *path = format!("{}:{path}", workspace_path.display());
    }
    env.insert("CODEX_HOME".into(), home.path().display().to_string());
    env.insert(
        "CODEX_SQLITE_HOME".into(),
        home.path().display().to_string(),
    );
    env.insert("TERM".into(), "xterm-256color".into());
    env.remove("OSC7577_TOKEN");
    env.remove("PROGRAM_RESUME_TOKEN");
    let token = "test-pane-token-0123456789";
    if matches!(command, "restore" | "resume") {
        env.retain(|key, _| {
            !key.starts_with("TMUX")
                && !key.starts_with("ZELLIJ")
                && !matches!(key.as_str(), "STY" | "SSH_TTY" | "SSH_CONNECTION")
        });
        env.insert("OSC7577_TOKEN".into(), token.into());
        env.insert("PROGRAM_RESUME_TOKEN".into(), LEGACY_RESUME_TOKEN.into());
        env.insert("OSC7577_TOKEN_CONTROL".into(), "unchanged".into());
    }
    let mut args = vec!["--no-alt-screen".to_string()];
    let mut steps: VecDeque<(&str, &[u8])> = VecDeque::new();
    if command == "start" {
        fs::create_dir_all(home.path().join("packages/app-server-daemon/current"))?;
    }
    let pid_file = home.path().join("app-server-daemon/daemon.pid");
    let result = async {
        let expected = if command == "restore" {
            MODEL_LABEL
        } else if matches!(command, "missing-resume" | "db-recovery") {
            if command == "db-recovery" {
                let sqlite = codex_state::SqliteConfig::new_for_testing(
                    home.path().to_path_buf().try_into()?,
                );
                fs::write(sqlite.state_db_path(), b"not a SQLite database")?;
            }
            let missing_id = "00000000-0000-0000-0000-000000000001";
            args.extend(["-c", "log_dir=logs", "resume", missing_id].map(str::to_owned));
            "NosavedsessionfoundwithID"
        } else if command == "invalid-add-dir" {
            args.extend(["--config", "log_dir=logs", "--sandbox", "read-only", "--add-dir", "."].map(str::to_owned));
            "Erroraddingdirectories:"
        } else if command == "start" {
            args.extend(["--search".into(), "--approve-for-me".into()]);
            steps.push_back((MODEL_LABEL, b"/daemon\r"));
            "Notconnectedtothelocalbackgroundserver"
        } else if command == "resume-fresh" {
            args.extend(["--sandbox", "read-only", "resume", "--approve-for-me", "--add-dir", ".", "--strict-config"].map(String::from));
            steps.push_back(("Nosessionsyet", b"\x1b"));
            steps.push_back((MODEL_LABEL, b"/status\r"));
            steps.push_back(("Sessionstatus", b"\x1b[C"));
            "Approveforme"
        } else if custom_oss {
            args.extend(["--oss".into(), "-m".into(), "gpt-5.6-terra".into()]);
            if command == "oss-custom-cli" {
                args.extend(["--local-provider".into(), "local".into()]);
            }
            steps.push_back(("provider:local", b"/daemon\r"));
            "Notconnectedtothelocalbackgroundserver"
        } else if command == "agents-untrusted" {
            args.push("agents".into());
            steps.push_back(("Notasksyet", b"n"));
            "entercontinue·escback"
        } else if elevated_launch || command == "restrictive-job" && elevated {
            if let Some(action) = command.strip_prefix("elevated-") {
                args.push(action.into());
                steps.push_back(("Nosessionsyet", b"\x1b"));
            }
            steps.push_back((MODEL_LABEL, b"\x14"));
            "Runningasadministrator:sharedbackgroundserverdisabled."
        } else if command == "restrictive-job" {
            steps.push_back((MODEL_LABEL, b"/daemon\r"));
            "Notconnectedtothelocalbackgroundserver"
        } else if bedrock_onboarding {
            // Only Bedrock should make the sign-in menu advertise another provider in this test.
            "UseanAPIkeyoranotherprovider"
        } else {
            args.extend([command.into(), "--strict-config".into()]);
            if command == "resume" {
                let thread_id = "00000000-0000-0000-0000-000000000001";
                let sessions = home.path().join("sessions/2025/01/05");
                fs::create_dir_all(&sessions)?;
                let metadata = serde_json::json!({
                    "timestamp": "2025-01-05T12:00:00Z",
                    "type": "session_meta",
                    "payload": {
                        "session_id": thread_id, "id": thread_id,
                        "timestamp": "2025-01-05T12:00:00Z", "cwd": workspace_path,
                        "originator": "codex", "cli_version": "0.0.0",
                        "source": "cli", "model_provider": "openai"
                    }
                });
                let message = serde_json::json!({
                    "timestamp": "2025-01-05T12:00:00Z",
                    "type": "event_msg",
                    "payload": {"type": "user_message", "message": "Saved resume session", "kind": "plain"}
                });
                fs::write(
                    sessions.join(format!("rollout-2025-01-05T12-00-00-{thread_id}.jsonl")),
                    format!("{metadata}\n{message}\n"),
                )?;
                steps.push_back(("Savedresumesession", b"\r"));
            } else {
                steps.push_back(("Nosessionsyet", b"\x1b"));
            }
            steps.push_back((MODEL_LABEL, b"/daemon\r"));
            "Notconnectedtothelocalbackgroundserver"
        };
        let program = if cfg!(windows) && command == "restrictive-job" {
            env.insert("CODEX_TEST_RESTRICTIVE_DAEMON_START".into(), "1".into());
            args = vec![
                "--exact".into(),
                "restrictive_launcher_uses_embedded_if_daemon_cannot_start".into(),
                "--nocapture".into(),
            ];
            std::env::current_exe()?
        } else {
            codex.clone()
        };
        let spawned = codex_utils_pty::spawn_pty_process(
            program.as_os_str(),
            &args,
            &workspace_path,
            &env,
            /*arg0*/ &None,
            codex_utils_pty::TerminalSize {
                rows: 40,
                cols: 120,
            },
            codex_utils_pty::ChildFds::Inherited(&[]),
        )
        .await?;
        let exit = spawned.exit_rx;
        let session = spawned.session;
        let writer = session.writer_sender();
        let mut stdout = spawned.stdout_rx;
        let mut output = String::new();
        let mut initial_agents_screen = String::new();
        let mut screen = vt100::Parser::new(
            /*rows*/ 40, /*cols*/ 120, /*scrollback_len*/ 0,
        );
        let mut queries: Vec<(&str, &[u8])> = vec![
            ("\x1b[6n", b"\x1b[1;1R"),
            ("\x1b[?u", b"\x1b[?0u\x1b[?1;2c"),
            ("\x1b[c", b"\x1b[?1;2c"),
            ("\x1b]10;?", b"\x1b]10;rgb:ffff/ffff/ffff\x1b\\"),
            ("\x1b]11;?", b"\x1b]11;rgb:0000/0000/0000\x1b\\"),
        ];
        let timeout = Duration::from_secs(45);
        let result = tokio::time::timeout(timeout, async {
            loop {
                let bytes = tokio::select! {
                    bytes = stdout.recv() => bytes,
                    // The first onboarding draw precedes its typeahead drain. Retry the
                    // main menu shortcut until the submenu appears (it has no option 3).
                    () = tokio::time::sleep(Duration::from_millis(/*millis*/ 250)),
                        if steps.front().is_some_and(|(ready, _)| *ready == "UseAmazonBedrock") => {
                            writer.send(b"3".to_vec()).await?;
                            continue;
                        }
                };
                let Some(bytes) = bytes else { break };
                output.push_str(&String::from_utf8_lossy(&bytes));
                screen.process(&bytes);
                if command == "resume" {
                    // The picker requires --strict-config, which a plain restore would drop.
                    ensure!(!output.contains("\x1b]7577;"));
                }
                for (query, reply) in &mut queries {
                    if !query.is_empty() && output.contains(*query) {
                        writer.send(reply.to_vec()).await?;
                        *query = "";
                    }
                }
                let text: String = screen
                    .screen()
                    .contents()
                    .chars()
                    .filter(|c| !c.is_whitespace())
                    .collect();
                if let Some((ready, input)) = steps.front()
                    && text.contains(ready)
                {
                    if command == "agents-untrusted" && *ready == "Notasksyet" {
                        initial_agents_screen = screen.screen().contents();
                        if !initial_agents_screen.contains("n new") {
                            continue;
                        }
                    }
                    // The model is visible before the thread attaches. Attachment dismisses
                    // an open status panel, so wait for the thread ID in the footer.
                    if (*ready == "test-model" || *input == b"/status\r")
                        && !screen.screen().contents().split_whitespace().any(|part| {
                            codex_protocol::ThreadId::from_string(part).is_ok()
                        })
                    {
                        continue;
                    }
                    writer.send(input.to_vec()).await?;
                    steps.pop_front();
                    output.clear();
                } else if steps.is_empty() && text.contains(expected) {
                    if command == "db-recovery" {
                        ensure!(home.path().join("db-backups").is_dir(), "expected a database backup");
                    }
                    if matches!(command, "missing-resume" | "db-recovery" | "invalid-add-dir") {
                        let hint = "-c/--configisdeprecatedforlog_dir.";
                        ensure!(
                            text.matches(hint).count() == 1
                                && text.split_once(expected).is_some_and(|(before, _)| before.contains(hint)),
                            "expected one migration hint before the {command} error: {}",
                            screen.screen().contents()
                        );
                    }
                    if command == "agents-untrusted" {
                        let transition = format!(
                            "{initial_agents_screen}\n\n--- Start a task ---\n\n{}",
                            screen.screen().contents()
                        )
                        .replace(&*workspace_path.to_string_lossy(), "[WORKSPACE]")
                        .replace(&*home.path().to_string_lossy(), "[CODEX_HOME]")
                        .replace("⌃g", "^g")
                        .replace("ctrl+g", "^g")
                        .replace("     tab/⇧tab filter", "tab/shift+tab filter");
                        let transition = transition.lines().map(str::trim_end).collect::<Vec<_>>().join("\n");
                        let snapshot = codex_utils_cargo_bin::find_resource!(
                            "tests/snapshots/daemon_startup__agents_overview_before_folder_consent.snap"
                        )?;
                        insta::with_settings!({snapshot_path => snapshot.parent().context("snapshot has no parent")?}, {
                            insta::assert_snapshot!("agents_overview_before_folder_consent", transition);
                        });
                    }
                    if command == "start" {
                        ensure!(!pid_file.exists(), "normal TUI started a background server");
                    } else if command == "restore" {
                        use base64::{Engine, engine::general_purpose::STANDARD};
                        use sha2::Digest;
                        // A provisional composer can show the model before the thread exists.
                        let status = screen.screen().contents();
                        let Some(id) = status.split_whitespace().find(|s| codex_protocol::ThreadId::from_string(s).is_ok()) else {
                            continue;
                        };
                        ensure!(!pid_file.exists());
                        let executable = codex.to_str().context("executable is not UTF-8")?;
                        let argv = [executable, "resume", id].map(|arg| STANDARD.encode(arg)).join(",");
                        let cwd = STANDARD.encode(workspace_path.to_str().context("workspace path is not UTF-8")?);
                        let restore = format!("argv={argv}:cwd={cwd}");
                        // Renaming a draft saves it. Its pane can then restore it until /quit.
                        for (input, action) in [("/rename saved-chat\r", restore.as_str()), ("/quit\r", "clear=1")] {
                            writer.send(input.as_bytes().to_vec()).await?;
                            loop {
                                if let Some((_, tail)) = output.split_once("\x1b]7577;")
                                    && let Some((frame, _)) = tail.split_once("\x1b\\")
                                {
                                    let (body, mac) = frame.rsplit_once(":mac=").context("missing MAC")?;
                                    let digest = sha2::Sha256::digest(format!("{body}:{token}"));
                                    ensure!(mac == format!("{digest:x}"), "invalid signature");
                                    let (owner, time) = body.split_once(":time=").context("missing time")?;
                                    let pid = owner.strip_prefix("pid=").context("missing PID")?.parse::<u32>()?;
                                    ensure!(pid > 0);
                                    #[cfg(target_os = "linux")]
                                    if action == restore {
                                        check_terminal_resume_procfs(pid, &codex, &workspace_path, token)?;
                                    }
                                    let (time, actual) = time.split_once(':').context("missing action")?;
                                    ensure!(chrono::Utc::now().timestamp().abs_diff(time.parse::<i64>()?) <= 60);
                                    ensure!(actual == action, "expected {action}, got {actual}");
                                    output.clear();
                                    break;
                                }
                                let bytes = stdout.recv().await.context("missing restore report")?;
                                screen.process(&bytes);
                                output.push_str(&String::from_utf8_lossy(&bytes));
                            }
                        }
                    } else if command == "oss-custom-config" {
                        ensure!(!pid_file.exists(), "custom provider started a daemon");
                    } else if elevated_launch {
                        ensure!(!home.path().join("app-server-daemon").exists());
                        ensure!(!home.path().join("packages/app-server-daemon").exists());
                    } else if bedrock_onboarding || command == "restrictive-job" {
                        ensure!(!pid_file.exists());
                    }
                    return Ok::<_, anyhow::Error>(());
                }
            }
            anyhow::bail!(
                "TUI exited before {expected}: {}",
                screen.screen().contents()
            )
        })
        .await;
        if matches!(
            command,
            "restore" | "missing-resume" | "db-recovery" | "invalid-add-dir"
        ) && matches!(result, Ok(Ok(())))
        {
            let status = tokio::time::timeout(Duration::from_secs(/*secs*/ 5), exit).await??;
            ensure!((status == 0) == (command == "restore"), "{command} exited with {status}");
        }
        Ok::<_, anyhow::Error>((
            session,
            result.with_context(|| format!("{command} timed out waiting for {}: {}", steps.front().map_or(expected, |(ready, _)| *ready), screen.screen().contents())),
        ))
    }
    .await;
    let (session, result) = result?;
    session.terminate();
    result??;
    Ok(())
}
