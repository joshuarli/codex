//! Explicit legacy-local compatibility fails closed without changing execution authority.

use super::focus_palette::PtyCodex;
use super::focus_palette::prepare_timed_startup;
use anyhow::Context;
use anyhow::Result;
use anyhow::ensure;
use codex_app_server_protocol::InitializeResponse;
use codex_app_server_protocol::JSONRPCMessage;
use futures::SinkExt;
use futures::StreamExt;
use serde_json::json;
use tokio::net::UnixListener;
use tokio_tungstenite::tungstenite::Message;

enum FeatureOverride {
    Enable,
    Disable,
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn incompatible_explicit_server_rejects_enabled_feature_without_fallback() -> Result<()> {
    FeatureOverride::Enable.check_rejection().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn incompatible_explicit_server_rejects_disabled_feature_without_fallback() -> Result<()> {
    FeatureOverride::Disable.check_rejection().await
}

impl FeatureOverride {
    async fn check_rejection(self) -> Result<()> {
        let enabled = matches!(self, Self::Enable);
        // The startup screen displays the cwd, so a checkout named "warning" can match early.
        let workspace = tempfile::tempdir_in("/tmp")?;
        let cwd = workspace.path().canonicalize()?;
        let home = tempfile::tempdir_in("/tmp")?;
        // A running daemon has already migrated its databases.
        prepare_timed_startup(home.path(), &cwd).await?;
        let config_path = home.path().join("config.toml");
        let config = std::fs::read_to_string(&config_path)?;
        std::fs::write(
            config_path,
            format!("tui.status_line = ['thread-id', 'run-state']\n{config}"),
        )?;
        let socket = codex_app_server_client::app_server_control_socket_path(home.path())?;
        std::fs::create_dir_all(
            socket
                .parent()
                .context("missing control socket directory")?,
        )?;
        let listener = UnixListener::bind(socket.as_path())?;
        let initialize = InitializeResponse {
            user_agent: "daemon-test/0.0.0".into(),
            codex_home: home.path().try_into()?,
            platform_family: std::env::consts::FAMILY.into(),
            platform_os: std::env::consts::OS.into(),
        };
        let server = tokio::spawn(async move {
            let mut socket = loop {
                let (stream, _) = listener.accept().await?;
                if let Ok(socket) = tokio_tungstenite::accept_async(stream).await {
                    break socket;
                }
            };
            while let Some(Ok(Message::Text(text))) = socket.next().await {
                let JSONRPCMessage::Request(request) = serde_json::from_str(&text)? else {
                    continue;
                };
                let response = match request.method.as_str() {
                    "initialize" => {
                        json!({"id": request.id, "result": initialize})
                    }
                    "config/read" => {
                        json!({"id": request.id, "result": {"config": {}, "layers": []}})
                    }
                    "configRequirements/read" => {
                        json!({"id": request.id, "result": {"requirements": null}})
                    }
                    "experimentalFeature/list" => json!({"id": request.id, "result": {"data": [{
                        "name": "api_key_model_discovery", "stage": "stable",
                        "displayName": null, "description": null, "announcement": null,
                        "enabled": !enabled, "defaultEnabled": true,
                    }], "nextCursor": null}}),
                    _ => panic!("unexpected request: {}", request.method),
                };
                socket
                    .send(Message::Text(response.to_string().into()))
                    .await?;
            }
            Ok::<_, anyhow::Error>(listener.into_std()?)
        });
        let feature = format!("features.api_key_model_discovery={enabled}");
        let endpoint = format!("unix://{}", socket.as_path().display());
        let mut terminal =
            PtyCodex::start_cli(&cwd, home, &["--remote", &endpoint, "-c", &feature])?;
        let rejected = terminal
            .wait_for_exit(std::time::Instant::now() + std::time::Duration::from_secs(30))?;
        ensure!(!rejected.success(), "incompatible explicit server launched");
        let screen = terminal.screen_contents();
        ensure!(screen.contains("api_key_model_discovery"), "{screen}");
        let listener = tokio::time::timeout(std::time::Duration::from_secs(5), server)
            .await
            .context("explicit compatibility connection did not finish")???;
        // It must not reconnect to restart a managed process or switch execution backends.
        ensure!(
            listener.accept().unwrap_err().kind() == std::io::ErrorKind::WouldBlock,
            "unexpected second daemon connection"
        );
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn approval_preset_is_scoped_to_the_initial_thread() -> Result<()> {
    let workspace = tempfile::tempdir()?;
    let cwd = workspace.path().canonicalize()?;
    for (args, shared) in [
        (&["--approve-for-me"][..], true),
        (
            &[
                "-s",
                "read-only",
                "-a",
                "never",
                "fork",
                "--last",
                "--all",
                "--not-so-yolo",
            ][..],
            true,
        ),
        (
            &["--approve-for-me", "-c", "approval_policy='never'"][..],
            false,
        ),
    ] {
        let home = tempfile::tempdir_in("/tmp")?;
        super::focus_palette::write_test_config_with_bundled_models(home.path(), &cwd)?;
        let path = home.path().join("config.toml");
        let config = std::fs::read_to_string(&path)?;
        std::fs::write(
            path,
            format!(
                "sandbox_mode = 'read-only'\napproval_policy = 'never'\ntui.status_line = ['permissions', 'approval-mode', 'thread-id']\n{config}\n[projects.'/']\ntrust_level = 'trusted'\n"
            ),
        )?;
        app_test_support::create_fake_rollout(
            home.path(),
            "2025-01-02T10-00-00",
            "2025-01-02T10:00:00Z",
            "Fork source",
            Some("openai"),
            /*git_info*/ None,
        )?;
        let (mut daemon, endpoint) = super::unix_daemon::start(home.path(), &[]).await?;
        let mut invocation = Vec::new();
        if shared {
            invocation.extend(["--remote", endpoint.as_str()]);
        }
        invocation.extend_from_slice(args);
        let mut terminal = PtyCodex::start_cli(&cwd, home, &invocation)?;
        // The trailing separator appears once the initial thread is attached.
        terminal.wait_for_screen("Approve for me ·")?;
        terminal.write_input(b"\x1b[200~/status\x1b[201~\r")?;
        terminal.wait_for_screen("Session status")?;
        // A PTY read can end mid-row. Wait for the row after Server or Permissions.
        terminal.wait_for_screen("Model:")?;
        let status = terminal.screen_contents();
        ensure!(
            status.contains("Local background server") == shared,
            "{args:?}: {status}"
        );
        // Ctrl+L moves one tab without an Escape prefix that could dismiss the panel.
        terminal.write_input(b"\x0c")?;
        terminal.wait_for_screen("Agents.md:")?;
        let status = terminal.screen_contents();
        // Managed network access and additional writable roots can change the label.
        ensure!(
            status
                .lines()
                .any(|line| line.contains("Permissions:")
                    && line.to_lowercase().contains("workspace")),
            "{args:?}: {status}"
        );
        terminal.write_input(b"\x1b")?;
        terminal.wait_for_screen("· Approve for me")?;
        terminal.write_input(b"\x1b[200~/new\x1b[201~\r")?;
        terminal.wait_for_screen("Read Only · never")?;
        drop(terminal);
        daemon.kill().await?;
    }
    Ok(())
}
