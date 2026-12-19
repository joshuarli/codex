//! A retired daemon update must not send telemetry or attempt installation.

use anyhow::Context as _;
use wiremock::Mock;
use wiremock::MockServer;
use wiremock::ResponseTemplate;

#[tokio::test]
async fn rejected_daemon_update_does_not_emit_update_telemetry() -> anyhow::Result<()> {
    let codex = codex_utils_cargo_bin::cargo_bin("codex")?;
    let server = MockServer::start().await;
    Mock::given(wiremock::matchers::path("/metrics"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;
    let home = tempfile::tempdir()?;
    std::fs::write(
        home.path().join("config.toml"),
        format!(
            "analytics.enabled = true\n[otel]\nmetrics_exporter = {{ otlp-http = {{ endpoint = \"{}/metrics\", protocol = \"json\" }} }}\n",
            server.uri(),
        ),
    )?;
    let output = tokio::process::Command::new(codex)
        .current_dir(home.path())
        .env("CODEX_HOME", home.path())
        .args([
            "app-server",
            "--analytics-default-enabled",
            "daemon",
            "update",
            "--from-cli",
            "--yes",
        ])
        .output()
        .await?;
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("does not start or modify"));
    assert!(
        server
            .received_requests()
            .await
            .context("metric requests")?
            .is_empty()
    );
    assert!(!home.path().join("app-server-daemon").exists());
    Ok(())
}
