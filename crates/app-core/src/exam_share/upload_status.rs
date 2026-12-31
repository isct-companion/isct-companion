//! How far the upload is, as the shells show it.
use super::upload_journal::Journal;
use super::*;
use std::sync::Mutex;

/// The upload in progress. Every change reaches the shells through the
/// account it belongs to (`Publisher::upload`).
pub(super) struct UploadTracker {
    progress: Mutex<Progress>,
    publisher: Arc<Publisher>,
}

struct Progress {
    status: ExamUploadStatus,
    cancel: Option<CancellationToken>,
}

/// One run of an upload or a recovery: what its end leaves in the journal is
/// the status that follows it, however the run ends.
pub(super) struct UploadRun<'a> {
    tracker: &'a UploadTracker,
    journal: &'a Journal,
}

impl UploadTracker {
    pub(super) fn new(publisher: Arc<Publisher>, status: ExamUploadStatus) -> Self {
        Self {
            progress: Mutex::new(Progress { status, cancel: None }),
            publisher,
        }
    }

    pub(super) fn cancel(&self) -> Result<(), ExamError> {
        let progress = self.progress.lock().map_err(|_| ExamError::Storage)?;
        if progress.status.cancellable {
            if let Some(cancel) = &progress.cancel {
                cancel.cancel();
            }
        }
        Ok(())
    }

    pub(super) fn settled(&self, pending: bool) {
        self.set(settled_status(pending), None);
    }

    pub(super) fn begin<'a>(
        &'a self,
        journal: &'a Journal,
        phase: ExamUploadPhase,
        cancel: &CancellationToken,
    ) -> UploadRun<'a> {
        self.set(mode(phase), Some(cancel.clone()));
        UploadRun { tracker: self, journal }
    }

    pub(super) fn update(&self, status: ExamUploadStatus) {
        if let Ok(mut progress) = self.progress.lock() {
            progress.status = status;
        }
        self.publisher.upload(status);
    }

    fn set(&self, status: ExamUploadStatus, cancel: Option<CancellationToken>) {
        if let Ok(mut progress) = self.progress.lock() {
            progress.status = status;
            progress.cancel = cancel;
        }
        self.publisher.upload(status);
    }
}

impl Drop for UploadRun<'_> {
    fn drop(&mut self) {
        self.tracker.settled(self.journal.is_kept());
    }
}

/// The status a run ends in: a journal left behind needs recovery.
pub(super) fn settled_status(pending: bool) -> ExamUploadStatus {
    mode(if pending {
        ExamUploadPhase::Pending
    } else {
        ExamUploadPhase::Idle
    })
}

pub(super) fn mode(phase: ExamUploadPhase) -> ExamUploadStatus {
    progress(phase, 0, 0)
}

pub(super) fn progress(phase: ExamUploadPhase, sent: u32, total: u32) -> ExamUploadStatus {
    ExamUploadStatus {
        phase,
        sent,
        total,
        // Once registration starts, stopping could publish it unseen.
        cancellable: matches!(phase, ExamUploadPhase::Preparing | ExamUploadPhase::Transferring),
    }
}
