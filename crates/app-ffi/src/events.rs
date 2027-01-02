//! What Core tells the phones without being asked, and the stream a shell
//! hears it on. An event is a hint: the value it names can always be read.
use crate::{json::project, types, SdkError};
use app_core::{
    events::CoreEvent as Told,
    ports::{EventError, EventSink},
};
use std::sync::{Arc, Mutex};
use tokio::sync::{broadcast, Mutex as AsyncMutex};
use tokio_util::sync::CancellationToken;

/// One of Core's events (`app_core::events::CoreEvent`).
#[derive(Clone, Debug, uniffi::Enum)]
// UniFFI transports values and does not expose Box<T>.
#[allow(clippy::large_enum_variant)]
pub enum CoreEvent {
    /// A commit changed records: query again what reads one of `changes`. An
    /// answer with a `seq` below this one's is stale.
    WorkspaceChanged {
        source: types::WorkspaceChangeSource,
        changes: Vec<types::WorkspaceChange>,
        seq: u64,
    },
    /// A year's stored catalog changed; `version` is its version by now.
    CatalogChanged {
        year: u16,
        version: u64,
    },
    /// The photo scan `operation_id` read `completed` of `total` cells.
    OcrProgress {
        operation_id: u64,
        completed: u64,
        total: u64,
    },
    /// Both accounts' sessions, as `Session::school_session` answers them.
    SchoolSession {
        snapshot: types::SchoolSessionSnapshot,
    },
    /// The page the person sees, as `Session::school_web_page` answers it.
    SchoolWebPage {
        page: types::SchoolWebPage,
    },
    /// A note to show for a while beside the address of the page at `site`.
    SchoolWebNotice {
        site: types::SchoolSite,
        notice: types::SchoolWebNotice,
    },
    SchoolIngest {
        outcome: types::IngestOutcome,
    },
    SchoolDownload {
        download: types::SchoolDownloadEvent,
    },
    /// The sync's progress, as `Session::sync_snapshot` answers it.
    SyncSnapshot {
        snapshot: types::SyncSnapshot,
    },
    /// The cloud sync, as `Session::cloud_state` answers it.
    CloudSyncState {
        state: types::SyncState,
    },
    /// When Core next has work, as `Session::wake_directive` answers it.
    WakeDirective {
        directive: types::WakeDirective,
    },
    /// The ScienceTokyoExam account or its upload changed.
    ExamAccount {
        account: types::ExamAccount,
    },
    /// The update checks' finding, as `Session::app_update` answers it.
    AppUpdate {
        update: types::AppUpdate,
    },
}

impl TryFrom<Told> for CoreEvent {
    type Error = SdkError;

    fn try_from(told: Told) -> Result<Self, SdkError> {
        Ok(match told {
            Told::WorkspaceChanged { source, changes, seq } => Self::WorkspaceChanged {
                source: project(source)?,
                changes: project(changes)?,
                seq,
            },
            Told::CatalogChanged { year, version } => Self::CatalogChanged { year, version },
            Told::OcrProgress { operation_id, completed, total } => {
                Self::OcrProgress { operation_id, completed, total }
            }
            Told::SchoolSession(snapshot) => Self::SchoolSession { snapshot: project(snapshot)? },
            Told::SchoolWebPage(page) => Self::SchoolWebPage { page: project(page)? },
            Told::SchoolWebNotice { site, notice } => Self::SchoolWebNotice {
                site: project(site)?,
                notice: project(notice)?,
            },
            Told::SchoolIngest(outcome) => Self::SchoolIngest { outcome: project(outcome)? },
            Told::SchoolDownload(download) => Self::SchoolDownload { download: project(download)? },
            Told::SyncSnapshot(snapshot) => Self::SyncSnapshot { snapshot: project(snapshot)? },
            Told::CloudSyncState(state) => Self::CloudSyncState { state: project(state)? },
            Told::WakeDirective(directive) => {
                Self::WakeDirective { directive: project(directive)? }
            }
            Told::ExamAccount(account) => Self::ExamAccount { account: project(account)? },
            Told::AppUpdate(update) => Self::AppUpdate { update: project(update)? },
        })
    }
}

#[derive(Clone, Debug, uniffi::Enum)]
#[allow(clippy::large_enum_variant)]
pub enum StreamUpdate {
    /// `sequence` counts the session's events.
    Event { sequence: u64, event: CoreEvent },
    /// The shell fell behind and `missed` events are gone: read every shown
    /// value again.
    SnapshotRequired { missed: u64 },
}

pub(crate) struct Events {
    sequence: Mutex<u64>,
    sender: broadcast::Sender<(u64, CoreEvent)>,
    closed: CancellationToken,
}

impl Events {
    pub(crate) fn new() -> Arc<Self> {
        let (sender, _) = broadcast::channel(128);
        Arc::new(Self {
            sequence: Mutex::new(0),
            sender,
            closed: CancellationToken::new(),
        })
    }

    pub(crate) fn publish(&self, event: CoreEvent) -> Result<(), SdkError> {
        let mut sequence = self.sequence.lock().map_err(|_| SdkError::closed())?;
        if self.closed.is_cancelled() {
            return Err(SdkError::closed());
        }
        *sequence = sequence.checked_add(1).ok_or_else(SdkError::closed)?;
        // Nobody listening is no failure.
        let _ = self.sender.send((*sequence, event));
        Ok(())
    }

    pub(crate) fn subscribe(&self) -> Result<Arc<Subscription>, SdkError> {
        let _sequence = self.sequence.lock().map_err(|_| SdkError::closed())?;
        if self.closed.is_cancelled() {
            return Err(SdkError::closed());
        }
        Ok(Arc::new(Subscription {
            receiver: AsyncMutex::new(self.sender.subscribe()),
            closed: self.closed.child_token(),
        }))
    }

    pub(crate) fn close(&self) {
        self.closed.cancel()
    }
}

impl EventSink for Events {
    fn emit(&self, told: Told) -> Result<(), EventError> {
        CoreEvent::try_from(told)
            .and_then(|event| self.publish(event))
            .map_err(|error| EventError::Delivery(error.to_string()))
    }
}

#[derive(uniffi::Object)]
pub struct Subscription {
    receiver: AsyncMutex<broadcast::Receiver<(u64, CoreEvent)>>,
    closed: CancellationToken,
}

impl Subscription {
    async fn receive(&self) -> Result<StreamUpdate, SdkError> {
        match self.receiver.lock().await.recv().await {
            Ok((sequence, event)) => Ok(StreamUpdate::Event { sequence, event }),
            Err(broadcast::error::RecvError::Lagged(missed)) => {
                Ok(StreamUpdate::SnapshotRequired { missed })
            }
            Err(broadcast::error::RecvError::Closed) => Err(SdkError::closed()),
        }
    }
}

#[uniffi::export]
impl Subscription {
    pub fn unsubscribe(&self) -> Result<(), SdkError> {
        self.closed.cancel();
        Ok(())
    }

    pub async fn next(&self) -> Result<StreamUpdate, SdkError> {
        tokio::select! {
            biased;
            _ = self.closed.cancelled() => Err(SdkError::closed()),
            update = self.receive() => update,
        }
    }
}
