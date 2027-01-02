//! The one read model of sync progress the shells show, built from what the
//! engine counts and the school sync plans from; it decides nothing.
mod attention;
mod row;
pub(crate) mod snapshot;

use super::{
    engine::Priority,
    school::{Held, Scope},
};
use app_school::session::auth::SchoolAuthProfile;
use app_school::session::{SchoolSessionState, SignInPresentation};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Refresh scopes that cover the failed keys.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RetryPlan {
    pub scopes: Vec<Scope>,
}

/// i18n key plus arguments; shells translate, Core never builds sentences.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "SyncLabel"))]
pub struct Label {
    pub key: String,
    /// An argument without a value is null.
    pub args: BTreeMap<String, Option<String>>,
}

/// Where data is read from, one status line each.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum SyncSource {
    Lms,
    Kyomu,
    /// The official data of Isct-Data, the course catalog included.
    References,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SyncFailure {
    /// `sync_runs.error_kind` code (`timeout`, `http-503`, …).
    pub kind: String,
    pub reason: Label,
    pub keys_failed: u32,
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub retry_at: Option<DateTime<Utc>>,
    /// What the failure's banner opens, a catalog key, beside its own retry
    /// (`RetryPlan`); `None` for a reason with nothing to add.
    pub explanation: Option<String>,
    /// Which pages of a run failed and why, one `page: reason` line each.
    /// Diagnostic text a person can quote in a report, not translated; only
    /// the runs of this launch hold it, `kind` is what is stored.
    pub detail: Option<String>,
}

/// One dataset being worked on now (or held). Shells show `total` as a
/// determinate bar only when it is `Some`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RunView {
    pub run: String,
    pub dataset: String, // sync_state::Dataset::name()
    pub label: Label,
    pub priority: Priority,
    pub done: u32,
    pub total: Option<u32>,
    pub current: Option<Label>, // e.g. the course being read
    /// Narrows a run to a page: `lms.course` key, offering id, year.
    pub scope: Option<String>,
    pub held: Option<Held>,
    pub failure: Option<SyncFailure>,
    pub retry: Option<RetryPlan>,
}

/// One source as the status line shows it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SourceView {
    pub source: SyncSource,
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub last_updated: Option<DateTime<Utc>>,
    pub running: bool,
    pub held: Option<Held>,
    pub failure: Option<SyncFailure>,
    pub retry: Option<RetryPlan>,
    /// The account's session state for school sources.
    pub session: Option<SchoolSessionState>,
    /// The school's maintenance notice for the source's site.
    pub maintenance: Option<String>,
    /// The one line a data-updates row shows for the source.
    pub status: DataStatus,
}

/// What a data-updates row shows: one state, decided for every row in one
/// order (`row::decide`), with the check times of the same freshness
/// records, so a row never says "not checked yet" beside a check time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct DataStatus {
    pub state: DataState,
    /// The newest complete read; `None` for a row that follows nothing.
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub checked_at: Option<DateTime<Utc>>,
    /// When a complete read last changed the stored data.
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub changed_at: Option<DateTime<Utc>>,
}

/// The state of a data-updates row, first match in this order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum DataState {
    /// The person turned the dataset off.
    Off,
    /// The dataset is chosen by a year the profile does not have yet.
    NeedsYear,
    Resetting,
    /// A read runs or is about to.
    Checking,
    /// The school's site is under maintenance, with its notice.
    Maintenance {
        note: Option<String>,
    },
    /// No credentials are saved for the source's account.
    NotConnected,
    /// The school refused the account or wants the person on its page.
    NeedsYou,
    Offline,
    /// The last read failed and waits for its retry.
    Failed {
        failure: SyncFailure,
    },
    /// Due reads wait: for Wi-Fi, the power saver, the app in front, a
    /// paused school host or a pause after a sign-in.
    Waiting {
        held: Held,
    },
    /// Nothing was read yet and nothing holds the first read.
    NeverChecked,
    /// The last read succeeded.
    Current,
}

/// One official dataset of Settings → Data updates.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ReferenceStatus {
    /// One of `reference_refresh::REFERENCE_KINDS`.
    pub kind: String,
    /// The year its file is chosen by: admission year for the study guide,
    /// academic year otherwise.
    pub year: Option<i32>,
    pub status: DataStatus,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SyncWork {
    Resetting,
    Active {
        run: String,
    },
    Held {
        run: String,
    },
    Problem,
    /// The school works on the site of `source` (`SourceView::source`), and
    /// nothing else asks for a look.
    Maintenance {
        source: SyncSource,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum SyncAttentionProblem {
    Account {
        profile: SchoolAuthProfile,
        presentation: Option<SignInPresentation>,
    },
    RunFailed {
        dataset: String,
        failure: SyncFailure,
        retry: Option<RetryPlan>,
    },
    SourceFailed {
        source: SyncSource,
        failure: SyncFailure,
        retry: Option<RetryPlan>,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SyncAttention {
    pub primary: Option<SyncWork>,
    pub problem: Option<SyncAttentionProblem>,
    pub busy: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SyncSnapshot {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub generation: u64,
    pub resetting: bool,
    pub attention: SyncAttention,
    pub runs: Vec<RunView>,
    pub sources: Vec<SourceView>,
    /// Each official dataset the person can follow, in
    /// `REFERENCE_KINDS` order.
    pub references: Vec<ReferenceStatus>,
}

#[cfg(feature = "ts")]
pub fn declarations(cfg: &ts_rs::Config) -> Vec<String> {
    use super::school::{Hint, View};
    use app_rules::school::site::SchoolSite;
    use app_school::session::{AccountWait, Network};
    use ts_rs::TS;
    vec![
        SchoolSite::decl(cfg),
        Priority::decl(cfg),
        Network::decl(cfg),
        Hint::decl(cfg),
        View::decl(cfg),
        Scope::decl(cfg),
        Label::decl(cfg),
        SyncSource::decl(cfg),
        Held::decl(cfg),
        RetryPlan::decl(cfg),
        AccountWait::decl(cfg),
        SyncFailure::decl(cfg),
        RunView::decl(cfg),
        SourceView::decl(cfg),
        DataStatus::decl(cfg),
        DataState::decl(cfg),
        ReferenceStatus::decl(cfg),
        SyncWork::decl(cfg),
        SyncAttentionProblem::decl(cfg),
        SyncAttention::decl(cfg),
        SyncSnapshot::decl(cfg),
    ]
}
