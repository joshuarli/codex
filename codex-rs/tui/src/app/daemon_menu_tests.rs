use super::*;
use crate::app::test_support::make_test_app;
use crate::chatwidget::tests::helpers::render_bottom_popup;
use crate::chatwidget::tests::make_chatwidget_manual_with_sender;
use crate::status::remote_connection::RemoteConnectionStatus;
use crossterm::event::KeyCode;
use pretty_assertions::assert_eq;

#[tokio::test]
async fn daemon_version_notice_preserves_manual_update_guidance() {
    let mut app = make_test_app().await;
    app.app_server_target = AppServerTarget::LocalDaemon {
        allow_embedded_fallback: true,
        endpoint: crate::RemoteAppServerEndpoint::UnixSocket {
            socket_path: AbsolutePathBuf::relative_to_current_dir("codex.sock").unwrap(),
        },
    };
    let view = app.agents_overview_view(Vec::new(), /*selected_thread_id*/ None);
    app.chat_widget.show_bottom_pane_view(Box::new(view));
    let mut notices = Vec::new();
    for (client, server, comparison) in [
        ("0.155.0-alpha.23", "0.155.0-alpha.22", "older than"),
        ("0.155.0-alpha.23", "0.156.0", "different from"),
        ("0.0.0", "0.156.0", "different from"),
    ] {
        app.local_settings.tui.show_server_version_notice = true;
        assert_eq!(
            app.initialize_server_version_notice(client, Some(server)),
            Some(format!(
                "A background Codex service is running v{server}, {comparison} your Codex CLI v{client}."
            ))
        );
        let overview = render_bottom_popup(&app.chat_widget, /*width*/ 100);
        notices.push(
            overview
                .lines()
                .find(|line| line.contains("Service v"))
                .unwrap()
                .trim()
                .to_string(),
        );
        assert_eq!(app.pending_update_action, None);

        app.local_settings.tui.show_server_version_notice = false;
        assert_eq!(
            app.initialize_server_version_notice(client, Some(server)),
            None
        );
        assert_eq!(
            app.agents_overview
                .view_state
                .lock()
                .unwrap()
                .server_version_notice,
            None
        );
    }
    insta::assert_snapshot!(notices.join("\n"), @"
    Service v0.155.0-alpha.22 < Codex CLI v0.155.0-alpha.23 · /daemon
    Service v0.156.0 ≠ Codex CLI v0.155.0-alpha.23 · /daemon
    Service v0.156.0 ≠ Codex CLI v0.0.0 · /daemon
    ");
}

#[tokio::test]
async fn legacy_local_and_embedded_status_offer_no_daemon_action() {
    for attached in [false, true] {
        let mut app = make_test_app().await;
        let (chat, _, mut rx, _) = make_chatwidget_manual_with_sender().await;
        app.chat_widget = chat;
        if attached {
            app.app_server_target = AppServerTarget::LocalDaemon {
                allow_embedded_fallback: false,
                endpoint: crate::RemoteAppServerEndpoint::UnixSocket {
                    socket_path: AbsolutePathBuf::relative_to_current_dir("codex.sock").unwrap(),
                },
            };
            app.chat_widget.remote_connection = Some(RemoteConnectionStatus {
                address: "local".into(),
                version: Some("v0.153.0".into()),
                is_local_daemon: true,
                is_managed_daemon: true,
            });
        }
        app.open_daemon_menu();
        let rendered = render_bottom_popup(&app.chat_widget, /*width*/ 80);
        assert!(rendered.contains(if attached {
            "Running daemon: v0.153.0"
        } else {
            "Not connected to the local background server."
        }));
        assert!(rendered.contains("This build does not start, restart or update"));
        assert!(!rendered.contains("Install latest"));
        assert!(!rendered.contains("Restart background server"));
        assert!(rendered.contains("Close"));
        app.chat_widget.handle_key_event(KeyCode::Enter.into());
        assert!(rx.try_recv().is_err());
        assert_eq!(app.pending_update_action, None);
    }
}
