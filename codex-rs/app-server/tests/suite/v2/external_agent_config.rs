use std::time::Duration;

use anyhow::Result;
use app_test_support::TestAppServer;
use codex_app_server_protocol::ConfigReadResponse;
use codex_app_server_protocol::RequestId;
use serde_json::json;
use tempfile::TempDir;
use tokio::time::timeout;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

#[tokio::test]
async fn retired_external_agent_import_methods_fail_closed() -> Result<()> {
    let codex_home = TempDir::new()?;
    let mut app = TestAppServer::builder()
        .with_codex_home(codex_home.path())
        .build_initialized_with_timeout(REQUEST_TIMEOUT)
        .await?;

    for (method, params) in [
        (
            "externalAgentConfig/detect",
            Some(json!({ "includeHome": true })),
        ),
        (
            "externalAgentConfig/import",
            Some(json!({ "migrationItems": [] })),
        ),
        (
            "externalAgentConfig/import/recordHistory",
            Some(json!({ "providerId": "fixture", "itemTypeResults": [] })),
        ),
        ("externalAgentConfig/import/readHistories", None),
    ] {
        let id = app.send_raw_request(method, params).await?;
        let error = timeout(
            REQUEST_TIMEOUT,
            app.read_stream_until_error_message(RequestId::Integer(id)),
        )
        .await??;
        assert_eq!(error.error.code, -32601, "{method}");
        assert_eq!(
            error.error.message, "external agent migration is not available in this build",
            "{method}"
        );
    }

    let id = app.send_raw_request("config/read", Some(json!({}))).await?;
    let _: ConfigReadResponse = timeout(REQUEST_TIMEOUT, app.read_response(id)).await??;
    Ok(())
}
