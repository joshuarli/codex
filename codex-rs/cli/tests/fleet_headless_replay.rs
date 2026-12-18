//! A narrow first retained contract for the fleet fork's actual `codex` entry point.
#![cfg(target_os = "linux")]

use std::fs;
use std::path::Path;
use std::time::Duration;

use anyhow::Context as _;
use assert_cmd::Command;
use core_test_support::responses;
use serde_json::Value;
use serde_json::json;

const MODEL: &str = "gpt-5.4";
const PROMPT: &str = "Run the read-only fixture command, then reply with its result.";
const CALL: &str = "fleet-exec-stdout";
const MARKER: &str = "CODEX_FLEET_SMOKE_STDOUT";
const ANSWER: &str = "CODEX_FLEET_SMOKE_DONE";

struct ReplayHome {
    home: std::path::PathBuf,
    work: std::path::PathBuf,
    temp: std::path::PathBuf,
}

impl ReplayHome {
    fn create(root: &Path) -> anyhow::Result<Self> {
        let paths = Self {
            home: root.join("home"),
            work: root.join("work"),
            temp: root.join("tmp"),
        };
        for directory in [&paths.home, &paths.work, &paths.temp] {
            fs::create_dir(directory)?;
        }
        Ok(paths)
    }

    fn exec(&self, proxy: &str) -> anyhow::Result<Command> {
        let codex = match std::env::var_os("CODEX_FLEET_REPLAY_BIN") {
            Some(path) => {
                fs::canonicalize(path).context("resolve the selected Codex comparator")?
            }
            None => codex_utils_cargo_bin::cargo_bin("codex")?,
        };
        let mut cli = Command::new(codex);
        cli.env_clear()
            .env("PATH", "/usr/local/bin:/usr/bin:/bin")
            .env("HOME", &self.home)
            .env("CODEX_HOME", &self.home)
            .env("CODEX_SQLITE_HOME", &self.home)
            .env("XDG_CACHE_HOME", &self.home)
            .env("XDG_CONFIG_HOME", &self.home)
            .env("XDG_DATA_HOME", &self.home)
            .env("XDG_STATE_HOME", &self.home)
            .env("TMPDIR", &self.temp)
            .env("HTTP_PROXY", proxy)
            .env("HTTPS_PROXY", proxy)
            .env("ALL_PROXY", proxy)
            .env("NO_PROXY", "127.0.0.1")
            .current_dir(&self.work)
            .args([
                "--no-daemon",
                "exec",
                "--ephemeral",
                "--json",
                "--skip-git-repo-check",
                "--sandbox",
                "read-only",
                "--color",
                "never",
                "-C",
            ])
            .arg(&self.work)
            .timeout(Duration::from_secs(60));
        Ok(cli)
    }
}

#[test]
fn fleet_headless_refuses_empty_prompt() -> anyhow::Result<()> {
    let scratch = tempfile::tempdir()?;
    let local = ReplayHome::create(scratch.path())?;
    // No model provider is configured; this exit must precede any request.
    local
        .exec("http://127.0.0.1:1")?
        .arg("-")
        .write_stdin("")
        .assert()
        .code(1)
        .stdout("")
        .stderr("No prompt provided via stdin.\n");
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires a Linux host that supports the normal Codex read-only sandbox"]
async fn fleet_headless_sse_tool_turn() -> anyhow::Result<()> {
    let scratch = tempfile::tempdir()?;
    let local = ReplayHome::create(scratch.path())?;
    let last = scratch.path().join("last.md");

    let server = responses::start_sse_server().await;
    let mock = responses::mount_sse_sequence(
        &server,
        vec![
            responses::sse(vec![
                responses::ev_response_created("fleet-response-1"),
                responses::ev_exec_command_call_with_args(
                    CALL,
                    &json!({
                        "cmd": format!("printf '{MARKER}\\n'"),
                        "shell": "/bin/sh",
                        "login": false,
                        "yield_time_ms": 10_000,
                    }),
                ),
                responses::ev_completed("fleet-response-1"),
            ]),
            responses::sse(vec![
                responses::ev_response_created("fleet-response-2"),
                responses::ev_assistant_message("fleet-message", ANSWER),
                responses::ev_completed("fleet-response-2"),
            ]),
        ],
    )
    .await;
    let url = server.uri();
    fs::write(
        local.home.join("config.toml"),
        format!(
            r#"model_provider = "fleet-local"
approval_policy = "never"
sandbox_mode = "read-only"
web_search = "disabled"
check_for_update_on_startup = false

[model_providers.fleet-local]
name = "Fleet loopback fixture"
base_url = "{url}/v1"
wire_api = "responses"
requires_openai_auth = false
supports_websockets = false
request_max_retries = 0
stream_max_retries = 0

[analytics]
enabled = false
"#,
        ),
    )?;

    // The loopback fixture does not forward requests; no real provider is configured.
    let mut cli = local.exec(&url)?;
    let output = cli
        .args(["--model", MODEL, "--output-last-message"])
        .arg(&last)
        .arg("-")
        .write_stdin(PROMPT)
        .assert()
        .success();

    let requests = mock.requests();
    let [initial, continuation] = requests.as_slice() else {
        anyhow::bail!("expected two Responses requests, saw {}", requests.len());
    };
    for request in &requests {
        anyhow::ensure!(
            request.header("authorization").is_none(),
            "unexpected auth header"
        );
        anyhow::ensure!(
            request.header("cookie").is_none(),
            "unexpected cookie header"
        );
        assert_eq!(request.path(), "/v1/responses");
        assert_eq!(request.body_json()["model"], MODEL);
        assert_eq!(request.body_json()["stream"], true);
    }
    assert!(initial.has_message_with_input_texts("user", |texts| texts == [PROMPT]));
    let (text, success) = continuation
        .function_call_output_content_and_success(CALL)
        .context("the second model request omitted the tool result")?;
    assert_ne!(success, Some(false));
    assert!(text.is_some_and(|text| text.contains(MARKER)));

    let stdout = std::str::from_utf8(&output.get_output().stdout)?;
    let events = stdout
        .lines()
        .map(serde_json::from_str::<Value>)
        .collect::<serde_json::Result<Vec<_>>>()?;
    assert!(events.iter().any(|event| {
        event["type"] == "thread.started"
            && event["thread_id"].as_str().is_some_and(|id| !id.is_empty())
    }));
    let command = events
        .iter()
        .find(|event| {
            event["type"] == "item.completed" && event["item"]["type"] == "command_execution"
        })
        .context("missing completed command event")?;
    assert_eq!(command["item"]["exit_code"], 0);
    assert_eq!(
        command["item"]["aggregated_output"]
            .as_str()
            .map(str::trim_end),
        Some(MARKER)
    );
    assert!(events.iter().any(|event| {
        event["type"] == "item.completed"
            && event["item"]["type"] == "agent_message"
            && event["item"]["text"] == ANSWER
    }));
    assert_eq!(
        events.last().and_then(|event| event["type"].as_str()),
        Some("turn.completed")
    );
    assert_eq!(fs::read_to_string(last)?, format!("{ANSWER}\n"));
    Ok(())
}
