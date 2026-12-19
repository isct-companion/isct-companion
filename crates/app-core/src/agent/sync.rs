//! Tools for how fresh the school data is: the states Settings → Data updates
//! shows, and its refresh button.
use super::dto::wire_name;
use super::reads::NoArgs;
use super::registry::{Effect, Tool};
use super::{AgentError, Context};
use app_jobs::{
    school::{Hint, Scope},
    status::{DataState, DataStatus},
    sync::PlanEngine,
};
use app_rules::school::site::SchoolSite;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

fn engine(cx: &Context<'_>) -> Result<PlanEngine, AgentError> {
    cx.sync
        .engine()
        .ok_or_else(|| AgentError::Unavailable("the app is closing".into()))
}

pub(super) struct SyncStatus;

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

impl Source {
    fn new(source: String, status: DataStatus) -> Self {
        let failure = match &status.state {
            DataState::Failed { failure } => Some(failure.kind.clone()),
            _ => None,
        };
        Self {
            source,
            state: state_name(&status.state).into(),
            checked_at: status.checked_at.map(|at| at.to_rfc3339()),
            changed_at: status.changed_at.map(|at| at.to_rfc3339()),
            failure,
        }
    }
}

/// `DataState`'s own names, without what else a state carries.
fn state_name(state: &DataState) -> &'static str {
    match state {
        DataState::Off => "off",
        DataState::NeedsYear => "needs-year",
        DataState::Resetting => "resetting",
        DataState::Checking => "checking",
        DataState::Maintenance { .. } => "maintenance",
        DataState::NotConnected => "not-connected",
        DataState::NeedsYou => "needs-you",
        DataState::Offline => "offline",
        DataState::Failed { .. } => "failed",
        DataState::Waiting { .. } => "waiting",
        DataState::NeverChecked => "never-checked",
        DataState::Current => "current",
    }
}

impl Tool for SyncStatus {
    const NAME: &'static str = "sync_status";
    const DESCRIPTION: &'static str = "How fresh the school data on this device is, source by source: when each was last read, whether it is being read now, and what keeps it from being read.";
    const EFFECT: Effect = Effect::Read;
    type Args = NoArgs;
    type Output = SyncAnswer;

    fn run(cx: &Context<'_>, _: NoArgs) -> Result<SyncAnswer, AgentError> {
        Ok(SyncAnswer {
            sources: engine(cx)?
                .snapshot()
                .sources
                .into_iter()
                .map(|source| Source::new(source.source, source.status))
                .collect(),
        })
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
    const EFFECT: Effect = Effect::LocalWrite;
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
        engine(cx)?.hint(Hint::Refresh { scope });
        Ok(Requested {
            source: wire_name(&source),
        })
    }
}
