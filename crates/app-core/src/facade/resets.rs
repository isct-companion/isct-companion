//! Clearing the school caches or everything on this device.
use super::Core;
use crate::reset::{self, Flight, ResetError, ResetReport, ResetRun, ResetScope};

impl Core {
    /// One reset at a time: a repeat with the same scope joins the running
    /// reset; a different scope is refused with [`ResetError::Busy`]. The
    /// reset runs as its own task, so a caller that stops waiting does not
    /// abort it halfway. A scope that needs the course folder is refused with
    /// [`ResetError::Unsupported`], before anything is cleared, while no
    /// shell named one.
    pub async fn reset(&self, scope: ResetScope) -> Result<ResetReport, ResetError> {
        let flight = self.reset_flight(scope)?;
        if matches!(scope, ResetScope::Everything) {
            self.owner_gate.close();
        }
        self.reset_lease.finish(flight).await
    }

    /// What a reset of `scope` would remove now, for the confirmation panel.
    /// `freed_bytes` counts database pages and downloaded files; it is an
    /// estimate, and a reset clears what exists when it runs.
    pub async fn reset_preview(&self, scope: ResetScope) -> Result<ResetReport, ResetError> {
        reset::preview(self.store.clone(), &self.course_files, scope).await
    }

    pub(crate) fn reset_flight(&self, scope: ResetScope) -> Result<Flight, ResetError> {
        self.reset_lease.start(scope, || {
            Ok(ResetRun {
                scope,
                store: self.store.clone(),
                engine: self.sync.clone(),
                widgets: self.widgets.clone(),
                sessions: self.sessions.clone(),
                anonymous: self.anonymous.get().cloned(),
                downloads: reset::downloads_folder(scope, &self.course_files)?,
                cloud: matches!(scope, ResetScope::Everything)
                    .then(|| self.runtime.cloud())
                    .flatten()
                    .and_then(|cloud| Some((cloud.clone(), cloud.services()?))),
            })
        })
    }
}
