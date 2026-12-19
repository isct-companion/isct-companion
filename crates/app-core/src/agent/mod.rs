//! The local MCP server's tools. Each tool is one contract in [`registry`]:
//! its arguments, its answer, its side effect and the changes it reads. The
//! desktop's HTTP adapter only exposes that list; it holds no tool names or
//! schemas of its own. Only the desktop serves MCP, so only it compiles
//! this module (the `agent` feature).

mod assignments;
mod content;
mod dto;
mod files;
mod logs;
mod reads;
mod registry;
#[cfg(debug_assertions)]
mod school;
mod submissions;
mod sync;
mod writes;

pub use registry::{tools, Effect, ToolSpec};

use crate::{
    assignments::{
        submissions::{SubmissionError, SubmissionService, Submissions},
        workspaces::AssignmentWorkspaces,
    },
    course_files::CourseFiles,
    Core,
};
use app_jobs::sync::PlanHints;
use app_local::store::{AgentWriteError, DataError, DataStore};
use app_rules::{
    error::{Coded, CoreFailure, ErrorCode, RuleError},
    workspace::{
        changes::WorkspaceChange,
        records::{self, text},
    },
};
use app_school::session;
use serde_json::Value;
use std::sync::Arc;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AgentError {
    #[error("IsctCompanion agent access is disabled in Settings.")]
    Disabled,
    #[error("unknown tool")]
    UnknownTool,
    #[error("{0}")]
    InvalidInput(String),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    Compatibility(String),
    #[error("{0}")]
    Storage(String),
    #[error("{0}")]
    Unavailable(String),
    #[error(transparent)]
    Diagnostics(#[from] app_infra::diagnostics::DiagnosticsError),
    /// An LMS write tool's failure, under its `submission-*` code.
    #[error(transparent)]
    Submission(SubmissionError),
}

impl Coded for AgentError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::Disabled => ErrorCode::AgentDisabled,
            Self::UnknownTool | Self::InvalidInput(_) => ErrorCode::InvalidInput,
            Self::Conflict(_) => ErrorCode::Conflict,
            Self::Compatibility(_) => ErrorCode::Compatibility,
            Self::Storage(_) => ErrorCode::Storage,
            Self::Unavailable(_) => ErrorCode::Unavailable,
            Self::Diagnostics(error) => error.code(),
            Self::Submission(error) => error.code(),
        }
    }
}

impl From<&str> for AgentError {
    fn from(message: &str) -> Self {
        Self::InvalidInput(message.to_string())
    }
}
impl From<String> for AgentError {
    fn from(message: String) -> Self {
        Self::InvalidInput(message)
    }
}
impl From<DataError> for AgentError {
    fn from(error: DataError) -> Self {
        match error {
            DataError::ExamUnavailable => Self::Unavailable(error.to_string()),
            DataError::InvalidInput(message) => Self::InvalidInput(message),
            DataError::StudyProfile(error) => Self::InvalidInput(error.to_string()),
            DataError::Conflict(message) => Self::Conflict(message),
            DataError::Compatibility(message) => Self::Compatibility(message),
            DataError::Storage(message) => Self::Storage(message),
            DataError::Open(error) => Self::Storage(error.to_string()),
        }
    }
}
impl From<RuleError> for AgentError {
    fn from(error: RuleError) -> Self {
        DataError::from(error).into()
    }
}
/// An operation fails under Core's own codes.
impl From<CoreFailure> for AgentError {
    fn from(failure: CoreFailure) -> Self {
        match failure.code {
            ErrorCode::InvalidInput | ErrorCode::NoteTooLarge => Self::InvalidInput(failure.detail),
            ErrorCode::Storage | ErrorCode::WriteDenied => Self::Storage(failure.detail),
            _ => Self::Compatibility(failure.detail),
        }
    }
}
impl From<AgentWriteError> for AgentError {
    fn from(error: AgentWriteError) -> Self {
        match error {
            AgentWriteError::Disabled => Self::Disabled,
            AgentWriteError::Data(error) => error.into(),
        }
    }
}

#[derive(Clone)]
pub struct AgentService {
    store: DataStore,
    files: CourseFiles,
    sync: PlanHints,
    workspaces: AssignmentWorkspaces,
    /// Core's submission service, or why it could not open.
    submissions: Submissions,
    /// The moment a call answers for; tests fix it.
    now: fn() -> chrono::DateTime<chrono::Utc>,
    /// The school sessions the dev-only school tools send with.
    #[cfg(debug_assertions)]
    sessions: session::SchoolSessions,
}

impl AgentService {
    pub(crate) fn new(
        store: DataStore,
        files: CourseFiles,
        sync: PlanHints,
        workspaces: AssignmentWorkspaces,
        submissions: Submissions,
        #[cfg(debug_assertions)] sessions: session::SchoolSessions,
    ) -> Self {
        Self {
            store,
            files,
            sync,
            workspaces,
            submissions,
            now: app_infra::clock::now,
            #[cfg(debug_assertions)]
            sessions,
        }
    }

    #[cfg(test)]
    fn with_clock(self, now: fn() -> chrono::DateTime<chrono::Utc>) -> Self {
        Self { now, ..self }
    }

    /// Runs one tool with its JSON arguments and answers with its JSON
    /// output, always an object. Access is checked on every call; a write
    /// checks it again inside its own transaction, and an LMS write also
    /// needs the person's LMS switch, which the submission service reads
    /// again before each request that changes the LMS.
    pub fn call(&self, name: &str, args: Value) -> Result<Value, AgentError> {
        let tool = registry::find(name).ok_or(AgentError::UnknownTool)?;
        if !self.store.agent_access_enabled()? {
            return Err(AgentError::Disabled);
        }
        if tool.effect == Effect::LmsWrite && !self.store.lms_writes_enabled()? {
            return Err(AgentError::Submission(SubmissionError::WritesDisabled));
        }
        let view = || load_view(&self.store, tool.reads);
        tool.run(
            &Context {
                store: &self.store,
                files: &self.files,
                sync: &self.sync,
                workspaces: &self.workspaces,
                submissions: self.submissions.as_ref().as_ref().map_err(String::as_str),
                view: &view,
                now: jst((self.now)())?,
                #[cfg(debug_assertions)]
                sessions: &self.sessions,
            },
            args,
        )
    }
}

impl Core {
    /// The tools as they run on this Core.
    pub fn agent(&self) -> AgentService {
        AgentService::new(
            self.store.clone(),
            self.course_files.clone(),
            self.sync.hints(),
            self.assignment_workspaces.clone(),
            self.submissions.clone(),
            #[cfg(debug_assertions)]
            self.sessions().clone(),
        )
    }
}

type View = (
    Arc<Value>,
    Arc<app_rules::schedule::school_reads::SchoolReads>,
);

/// What a tool runs against: the store, and the view its declared changes
/// load (tests swap in a view over every field).
pub(crate) struct Context<'a> {
    store: &'a DataStore,
    files: &'a CourseFiles,
    sync: &'a PlanHints,
    workspaces: &'a AssignmentWorkspaces,
    submissions: Result<&'a SubmissionService, &'a str>,
    view: &'a dyn Fn() -> Result<View, AgentError>,
    /// One moment for the whole call, in Japan time.
    now: chrono::DateTime<chrono::FixedOffset>,
    #[cfg(debug_assertions)]
    sessions: &'a session::SchoolSessions,
}

impl Context<'_> {
    fn view(&self) -> Result<View, AgentError> {
        (self.view)()
    }
}

/// The fields of the shared view cache that `reads` name.
fn load_view(store: &DataStore, reads: &[WorkspaceChange]) -> Result<View, AgentError> {
    let fields = app_rules::workspace::changes::loaded_fields(reads.iter().copied());
    let (workspace, school, _) = store.view(&fields)?;
    Ok((workspace, school))
}

/// School requests are async; a tool runs on a blocking thread of the shell's
/// runtime, so it waits for them there.
fn runtime() -> Result<tokio::runtime::Handle, AgentError> {
    tokio::runtime::Handle::try_current()
        .map_err(|_| AgentError::Compatibility("no async runtime for school requests".into()))
}

/// `value`, or an error naming the empty argument.
fn non_empty<'a>(value: &'a str, name: &str) -> Result<&'a str, AgentError> {
    if value.trim().is_empty() {
        return Err(AgentError::InvalidInput(format!("{name} is required")));
    }
    Ok(value)
}

fn visible_rows(workspace: &Value, key: &str) -> Vec<Value> {
    records::array(workspace, key)
        .iter()
        .filter(|row| records::visible(row))
        .cloned()
        .collect()
}

/// `YYYY-nQ` → (year, quarter).
fn parse_term(term: &str) -> Result<(i64, &str), AgentError> {
    let invalid = || format!("term must look like 2026-3Q, got {term}");
    let (year, quarter) = term.split_once('-').ok_or_else(invalid)?;
    let year = year
        .parse::<i64>()
        .ok()
        .filter(|year| (1000..=9999).contains(year))
        .ok_or_else(invalid)?;
    if !matches!(quarter, "1Q" | "2Q" | "3Q" | "4Q") {
        return Err(invalid().into());
    }
    Ok((year, quarter))
}

fn jst(
    now: chrono::DateTime<chrono::Utc>,
) -> Result<chrono::DateTime<chrono::FixedOffset>, AgentError> {
    let offset = chrono::FixedOffset::east_opt(9 * 3600)
        .ok_or_else(|| AgentError::Compatibility("Japan time offset is unavailable".into()))?;
    Ok(now.with_timezone(&offset))
}

fn fallback_term(date: chrono::NaiveDate) -> String {
    app_rules::workspace::dates::Term::by_month(date).to_string()
}

#[cfg(test)]
#[path = "../tests/agent.rs"]
mod tests;
