//! Ensures launch observations survive setup failures.

use crate::terminal_size_telemetry::LaunchTags;

/// Record the connection mode or update handoff once. Other early exits are unconfirmed.
pub(super) struct Launch<F: FnOnce(&'static str) -> LaunchTags>(pub(super) Option<F>);

impl<F: FnOnce(&'static str) -> LaunchTags> Launch<F> {
    pub(super) fn record(mut self, app_server_mode: &'static str) -> LaunchTags {
        self.0
            .take()
            .map(|record| record(app_server_mode))
            .unwrap_or_default()
    }
}

impl<F: FnOnce(&'static str) -> LaunchTags> Drop for Launch<F> {
    fn drop(&mut self) {
        if let Some(record) = self.0.take() {
            record("unconfirmed");
        }
    }
}
