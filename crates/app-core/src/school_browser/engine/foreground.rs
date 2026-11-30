//! Foreground delivery from the local agent to the main window and its resident Web tab.
use super::{Guarded, SchoolBrowserEngine, SchoolBrowserError, SchoolSite, WebPhase};
use serde::Serialize;
use std::sync::atomic::Ordering;
use url::Url;

/// Only the bundled main window receives the route. The MCP receipt contains just the ID.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingSchoolOpen {
    pub operation_id: u64,
    pub url: String,
}

impl SchoolBrowserEngine {
    /// Called once the main window has claimed this exact target and has a presenter.
    pub fn open_claimed(
        &self,
        id: u64,
        site: SchoolSite,
        surface: &str,
        entry: super::SchoolWebEntry,
    ) -> Result<super::SchoolWebResult, SchoolBrowserError> {
        self.open_page(site, surface, entry, Some(id))
    }

    pub(crate) fn request_lms(&self, url: Url) -> Result<u64, SchoolBrowserError> {
        if self.0.tasks.is_closed() {
            return Err(SchoolBrowserError::Stopped);
        }
        let id = self.0.state.with(|s| {
            // The renderer ignores older notifications. Allocate in pending-slot order.
            let id = self.0.next_action.fetch_add(1, Ordering::Relaxed);
            if let Some(old) = s.pending_open.replace(PendingSchoolOpen {
                operation_id: id,
                url: url.into(),
            }) {
                s.inspection.mark(old.operation_id, WebPhase::Superseded);
            }
            s.inspection
                .begin(id, SchoolSite::ScienceLms, WebPhase::Queued);
            id
        });
        if let Err(error) = self.0.browser.request_foreground() {
            self.presentation_failed(id);
            return Err(error.into());
        }
        Ok(id)
    }

    /// A superseded renderer may finish late. It can only release its own
    /// still-pending route, never cancel a launched school operation.
    pub fn abandon_pending_open(&self, id: u64, failed: bool) {
        self.0.state.with(|s| {
            if s.pending_open
                .as_ref()
                .is_some_and(|pending| pending.operation_id == id)
            {
                s.pending_open = None;
                s.inspection.mark(
                    id,
                    if failed {
                        WebPhase::Failed
                    } else {
                        WebPhase::Cancelled
                    },
                );
            }
        });
    }

    pub fn pending_open(&self) -> Option<PendingSchoolOpen> {
        self.0.state.guard().pending_open.clone()
    }

    pub fn cancel_pending_open(&self) {
        self.0.state.with(|s| {
            if let Some(pending) = s.pending_open.take() {
                s.inspection.mark(pending.operation_id, WebPhase::Cancelled);
            }
        });
    }

    pub fn presentation_failed(&self, id: u64) {
        self.0.state.with(|s| {
            if s.pending_open
                .as_ref()
                .is_some_and(|p| p.operation_id == id)
            {
                s.pending_open = None;
            }
            s.inspection.mark(id, WebPhase::Failed);
        });
    }

    pub fn claim_open(
        &self,
        id: u64,
        site: SchoolSite,
        target: &str,
    ) -> Result<(), SchoolBrowserError> {
        self.0.state.with(|s| {
            let pending = &mut s.pending_open;
            if site != SchoolSite::ScienceLms
                || !pending
                    .as_ref()
                    .is_some_and(|p| p.operation_id == id && p.url == target)
            {
                return Err(SchoolBrowserError::InvalidInput(
                    "School web request is no longer pending.".into(),
                ));
            }
            *pending = None;
            Ok(())
        })
    }
}
