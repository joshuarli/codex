//! The managed daemon is retired; foreground app-server stdio remains supported.

use std::process::Stdio;

use anyhow::Context;
use anyhow::Result;
use anyhow::ensure;
use predicates::str::contains;
use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncWriteExt;

#[test]
fn retired_daemon_routes_reject_without_creating_state() -> Result<()> {
    let home = tempfile::tempdir()?;
    let codex = codex_utils_cargo_bin::cargo_bin("codex")?;
    for args in [
        &["app-server", "daemon", "start"][..],
        &["app-server", "daemon", "restart"][..],
        &["app-server", "daemon", "bootstrap", "--remote-control"][..],
        &["app-server", "daemon", "update"][..],
        &["app-server", "daemon", "update", "--from-cli", "--yes"][..],
        &["app-server", "daemon", "enable-remote-control"][..],
        &["app-server", "daemon", "disable-remote-control"][..],
        &["app-server", "daemon", "pid-update-loop"][..],
        &[
            "app-server",
            "daemon",
            "pid-update-loop",
            "--check-package-ownership",
        ][..],
        &["app-server", "--stdio", "--managed-daemon"][..],
        &["remote-control", "start"][..],
    ] {
        assert_cmd::Command::new(&codex)
            .current_dir(home.path())
            .env("CODEX_HOME", home.path())
            .args(args)
            .assert()
            .failure()
            .stderr(contains("foreground"));
        assert!(!home.path().join("app-server-daemon").exists(), "{args:?}");
        assert!(
            !home.path().join("packages/app-server-daemon").exists(),
            "{args:?}"
        );
    }
    let stopped = assert_cmd::Command::new(&codex)
        .current_dir(home.path())
        .env("CODEX_HOME", home.path())
        .args(["app-server", "daemon", "stop"])
        .assert()
        .success();
    let output: Value = serde_json::from_slice(&stopped.get_output().stdout)?;
    assert_eq!(output["status"], "notRunning");
    assert!(!home.path().join("app-server-daemon/daemon.pid").exists());
    Ok(())
}

#[tokio::test]
async fn foreground_stdio_with_compatibility_flag_keeps_protocol_and_creates_no_daemon()
-> Result<()> {
    let home = tempfile::tempdir()?;
    let mut child = tokio::process::Command::new(codex_utils_cargo_bin::cargo_bin("codex")?)
        .current_dir(home.path())
        .env("CODEX_HOME", home.path())
        .env_remove("CODEX_ACCESS_TOKEN")
        .env_remove("CODEX_API_KEY")
        .env_remove("OPENAI_API_KEY")
        .env_remove("OPENAI_FEDERATION_RULE_ID")
        .env_remove("OPENAI_IDENTITY_TOKEN_FILE")
        .env_remove("OPENAI_WORKLOAD_IDENTITY_CONTEXT")
        .args(["--no-daemon", "app-server", "--stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let mut stdin = child.stdin.take().context("foreground stdin")?;
    let mut replies =
        tokio::io::BufReader::new(child.stdout.take().context("foreground stdout")?).lines();
    let messages = async {
        let init = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
            "clientInfo":{"name":"fleet-stdio-test","version":"0.0.0"},
            "capabilities":{"experimentalApi":true}
        }});
        stdin.write_all(format!("{init}\n").as_bytes()).await?;
        let initialized = receive_reply(&mut replies, 1).await?;
        ensure!(initialized["result"].is_object(), "{initialized}");
        let ready = json!({"jsonrpc":"2.0","method":"initialized"});
        let read =
            json!({"jsonrpc":"2.0","id":2,"method":"config/read","params":{"includeLayers":false}});
        stdin
            .write_all(format!("{ready}\n{read}\n").as_bytes())
            .await?;
        let config = receive_reply(&mut replies, 2).await?;
        ensure!(config["result"]["config"].is_object(), "{config}");
        drop(stdin);
        ensure!(
            child.wait().await?.success(),
            "foreground server failed to shut down"
        );
        anyhow::Ok(())
    };
    tokio::time::timeout(std::time::Duration::from_secs(30), messages).await??;
    assert!(!home.path().join("app-server-daemon").exists());
    Ok(())
}

async fn receive_reply(
    lines: &mut tokio::io::Lines<tokio::io::BufReader<tokio::process::ChildStdout>>,
    id: i64,
) -> Result<Value> {
    while let Some(line) = lines.next_line().await? {
        let message: Value = serde_json::from_str(&line).context("app-server JSONL")?;
        if message["id"] == id {
            return Ok(message);
        }
    }
    anyhow::bail!("foreground app server exited without response {id}")
}
