//! What Core tells a shell without being asked, and the port it tells it
//! through. An event is a hint: the value it names can always be read again.
use app_jobs::{
    cloud::SyncState,
    engine::WakeDirective,
    events::{IngestOutcome, JobEvent, JobEvents},
    public::updates,
    status::SyncSnapshot,
};
use app_local::store::WorkspaceChangeSource;
use app_rules::{
    error::{Coded, ErrorCode},
    school::site::SchoolSite,
    workspace::changes::WorkspaceChange,
};
use app_school::{
    browser::{SchoolWebEvent, SchoolWebNotice, SchoolWebPage},
    session::SchoolSessionSnapshot,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Clone, Debug, thiserror::Error, Eq, PartialEq)]
pub enum EventError {
    #[error("{0}")]
    Delivery(String),
}

impl Coded for EventError {
    fn code(&self) -> ErrorCode {
        ErrorCode::Callback
    }
}

/// The shell's own event bridge.
pub trait EventSink: Send + Sync {
    fn emit(&self, event: CoreEvent) -> Result<(), EventError>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SchoolDownloadState {
    Started,
    Done,
    Failed,
}

/// A file a school page handed over: a download, or a save from the PDF viewer.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchoolDownloadEvent {
    pub site: SchoolSite,
    pub state: SchoolDownloadState,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// Shells can read the current snapshot if an event arrives before the UI opens.
#[derive(Clone, Debug)]
pub enum CoreEvent {
    WorkspaceChanged {
        source: WorkspaceChangeSource,
        /// What the commits behind this event changed, sorted. Background
        /// changes arrive merged, at most once per source and
        /// `workspace_changes::COALESCE_WINDOW`; a query reads again when
        /// one of its reads is named.
        changes: Vec<WorkspaceChange>,
        /// `DataStore::commit_seq` once the commits behind this event had
        /// landed; a query result with an older `seq` is stale.
        seq: u64,
    },
    /// One year's stored catalog changed: its offerings or the official
    /// search form's choices. A finder showing `year` queries again.
    /// Arrives at most once per `workspace_changes::COALESCE_WINDOW`
    /// while a download lands department by department; `version` is the
    /// catalog version (a finder page's `catalogVersion`) once it landed.
    CatalogChanged {
        year: u16,
        version: u64,
    },
    OcrProgress {
        operation_id: u64,
        completed: u64,
        total: u64,
    },
    /// Both accounts' sessions, whenever they change.
    SchoolSession(SchoolSessionSnapshot),
    /// The page the person sees of the site on screen changed; read
    /// `SchoolBrowserEngine::page` for the current value.
    SchoolWebPage(SchoolWebPage),
    SchoolWebNotice {
        site: SchoolSite,
        notice: SchoolWebNotice,
    },
    SchoolIngest(IngestOutcome),
    SchoolDownload(SchoolDownloadEvent),
    /// Sync progress and source status; read `Core::sync_snapshot` for the
    /// current value.
    SyncSnapshot(SyncSnapshot),
    CloudSyncState(SyncState),
    /// When Core next has work; read `Core::wake_directive` for the current
    /// value. The shell's one timer follows it.
    WakeDirective(WakeDirective),
    /// The ScienceTokyoExam account or its upload changed; the `Account`
    /// action reads the current value.
    ExamAccount(crate::exam_share::ExamAccount),
    /// What the update checks found; read `Core::app_update` for the
    /// current value.
    AppUpdate(updates::AppUpdate),
    /// An agent asked for a step of the account form: bring the app forward
    /// and open what `Core::take_account_setup` names.
    #[cfg(feature = "agent")]
    AccountSetup,
}

impl CoreEvent {
    pub fn name(&self) -> &'static str {
        match self {
            Self::WorkspaceChanged { .. } => "workspace-changed",
            Self::CatalogChanged { .. } => "catalog-changed",
            Self::OcrProgress { .. } => "ocr-progress",
            Self::SchoolSession(_) => "school-session",
            Self::SchoolWebPage(_) => "school-web-page",
            Self::SchoolWebNotice { .. } => "school-web-notice",
            Self::SchoolIngest(_) => "school-ingest",
            Self::SchoolDownload(_) => "school-download",
            Self::SyncSnapshot(_) => "sync-snapshot",
            Self::CloudSyncState(_) => "cloud-sync-state",
            Self::WakeDirective(_) => "wake-directive",
            Self::ExamAccount(_) => "exam-account",
            Self::AppUpdate(_) => "app-update",
            #[cfg(feature = "agent")]
            Self::AccountSetup => "account-setup",
        }
    }

    pub fn payload(&self) -> Value {
        match self {
            Self::WorkspaceChanged {
                source,
                changes,
                seq,
            } => json!({ "source": source, "changes": changes, "seq": seq }),
            Self::CatalogChanged { year, version } => {
                json!({ "year": year, "version": version })
            }
            Self::OcrProgress {
                operation_id,
                completed,
                total,
            } => json!({
                "operationId": operation_id,
                "completed": completed,
                "total": total,
            }),
            Self::SchoolSession(snapshot) => json!(snapshot),
            Self::SchoolWebPage(page) => json!(page),
            Self::SchoolWebNotice { site, notice } => {
                let mut payload = json!(notice);
                payload["site"] = json!(site);
                payload
            }
            Self::SchoolIngest(outcome) => json!(outcome),
            Self::SchoolDownload(event) => json!(event),
            Self::SyncSnapshot(snapshot) => json!(snapshot),
            Self::CloudSyncState(state) => json!(state),
            Self::WakeDirective(directive) => json!(directive),
            Self::ExamAccount(account) => json!(account),
            Self::AppUpdate(update) => json!(update),
            #[cfg(feature = "agent")]
            Self::AccountSetup => Value::Null,
        }
    }
}

impl From<SchoolWebEvent> for CoreEvent {
    fn from(event: SchoolWebEvent) -> Self {
        match event {
            SchoolWebEvent::Page(page) => Self::SchoolWebPage(page),
            SchoolWebEvent::Notice { site, notice } => Self::SchoolWebNotice { site, notice },
        }
    }
}

impl From<JobEvent> for CoreEvent {
    fn from(event: JobEvent) -> Self {
        match event {
            JobEvent::SchoolIngest(outcome) => Self::SchoolIngest(outcome),
            JobEvent::SyncSnapshot(snapshot) => Self::SyncSnapshot(snapshot),
            JobEvent::WakeDirective(directive) => Self::WakeDirective(directive),
            JobEvent::CloudSyncState(state) => Self::CloudSyncState(state),
            JobEvent::AppUpdate(update) => Self::AppUpdate(update),
        }
    }
}

pub(crate) fn job_events(sink: Arc<dyn EventSink>) -> JobEvents {
    Arc::new(move |event| {
        let _ = sink.emit(event.into());
    })
}

pub fn cloud_events(sink: Arc<dyn EventSink>) -> Arc<dyn Fn(SyncState) + Send + Sync> {
    let events = job_events(sink);
    Arc::new(move |state| events(JobEvent::CloudSyncState(state)))
}

pub(crate) fn update_events(
    sink: Arc<dyn EventSink>,
) -> Arc<dyn Fn(updates::AppUpdate) + Send + Sync> {
    let events = job_events(sink);
    Arc::new(move |update| events(JobEvent::AppUpdate(update)))
}

#[cfg(test)]
#[path = "tests/events.rs"]
mod tests;
