//! Tools for how fresh the school data is: the states Settings → Data updates
//! shows, and its refresh button.
use super::dto::wire_name;
use super::registry::{Level, Tool};
use super::{AgentError, Context};
use app_jobs::{
    school::{Hint, Scope},
    status::{DataState, DataStatus},
};
use app_rules::school::site::SchoolSite;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Serialize, JsonSchema)]
pub(super) struct SyncAnswer {
    sources: Vec<Source>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Source {
    /// lms, kyomu (教務Web), catalog or references (the calendar, exams and
    /// guides Isct-Data publishes).
    source: String,
    /// current, checking, never-checked, waiting, offline, failed,
    /// maintenance, not-connected, needs-you (the person has to sign in in
    /// the app), needs-year, resetting or off.
    state: String,
    /// When it was last read in full, RFC 3339.
    #[serde(skip_serializing_if = "Option::is_none")]
    checked_at: Option<String>,
    /// When a read last changed the stored data, RFC 3339.
    #[serde(skip_serializing_if = "Option::is_none")]
    changed_at: Option<String>,
    /// Why the last read failed, as a code.
    #[serde(skip_serializing_if = "Option::is_none")]
    failure: Option<String>,
}

/// What of `sync.status` the answer is made from.
#[derive(Deserialize)]
pub(super) struct Snapshot {
    sources: Vec<SourceRow>,
}

#[derive(Deserialize)]
struct SourceRow {
    source: String,
    status: DataStatus,
}

impl From<Snapshot> for SyncAnswer {
    fn from(snapshot: Snapshot) -> Self {
        let source = |SourceRow { source, status }| Source {
            source,
            state: serde_json::to_value(&status.state)
                .ok()
                .and_then(|state| state["kind"].as_str().map(str::to_owned))
                .unwrap_or_default(),
            checked_at: status.checked_at.map(|at| at.to_rfc3339()),
            changed_at: status.changed_at.map(|at| at.to_rfc3339()),
            failure: match status.state {
                DataState::Failed { failure } => Some(failure.kind),
                _ => None,
            },
        };
        Self {
            sources: snapshot.sources.into_iter().map(source).collect(),
        }
    }
}

pub(super) struct SyncRefresh;

#[derive(Clone, Copy, Default, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Wanted {
    /// Every source.
    #[default]
    Everything,
    /// Courses, material and assignments.
    Lms,
    /// 教務Web: registrations, grades and credits.
    Kyomu,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct RefreshArgs {
    /// What to read again; everything when left out.
    #[serde(default)]
    source: Wanted,
}

#[derive(Serialize, JsonSchema)]
pub(super) struct Requested {
    /// What was asked for.
    source: String,
}

impl Tool for SyncRefresh {
    const NAME: &'static str = "sync_refresh";
    const DESCRIPTION: &'static str = "Read the school data again now, as the app's refresh button does. It returns at once: sync_status says when a source is no longer `checking`. The app refreshes on its own, so use it only when the person asks or the data is too old.";
    const LEVEL: Level = Level::Local;
    const IDEMPOTENT: bool = true;
    const OPEN_WORLD: bool = true;
    type Args = RefreshArgs;
    type Output = Requested;

    fn run(cx: &Context<'_>, RefreshArgs { source }: RefreshArgs) -> Result<Requested, AgentError> {
        let site = |site| Scope::Site { site };
        let scope = match source {
            Wanted::Everything => Scope::Everything,
            Wanted::Lms => site(SchoolSite::ScienceLms),
            Wanted::Kyomu => site(SchoolSite::Kyomu),
        };
        cx.core.sync.hint(Hint::Refresh { scope });
        Ok(Requested {
            source: wire_name(&source),
        })
    }
}
