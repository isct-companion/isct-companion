//! The one read model of sync progress: runs with real counts, and one line
//! per source.
//!
//! Labels are i18n keys: a run is `sync.run.<dataset>` (dots of the dataset
//! name as dashes, e.g. `sync.run.lms-course`) with `term` (`current`,
//! `past` or null) and `scope`; the key being read is
//! `sync.current.<dataset>` with `title` and `key`.
use super::{
    row::{decide, StatusFacts},
    Label, ReferenceStatus, RetryPlan, RunView, SourceView, SyncAttention, SyncAttentionProblem,
    SyncFailure, SyncSnapshot, SyncWork,
};
use crate::{
    engine::Priority,
    school::{
        inputs::Inputs,
        planner::{Candidate, Group},
        Held, Scope,
    },
};
use app_rules::freshness::failure::ReadFailure;
use app_rules::freshness::{Dataset, Key, KeyState};
use app_rules::school::site::SchoolSite;
use app_school::session::auth::SchoolAuthProfile;
use app_school::session::AccountWait;
use app_school::session::{SchoolSessionState, SignInPresentation};
use chrono::{DateTime, Utc};
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    time::Instant,
};

/// One account as its session snapshot last said, for the status line only:
/// the planner never reads it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Shown {
    pub(crate) state: SchoolSessionState,
    pub(crate) presentation: SignInPresentation,
    pub(crate) maintenance: Option<String>,
}

/// One failed key of a run.
pub(crate) struct FailedKey {
    pub(crate) kind: ReadFailure,
    pub(crate) retry: Option<DateTime<Utc>>,
    pub(crate) reason: String,
}

/// One run in the snapshot: the keys of one group that became due
/// together, counted as they finish.
pub(crate) struct Batch {
    pub(crate) run: String,
    pub(crate) group: Group,
    pub(crate) priority: Priority,
    pub(crate) pending: BTreeSet<Key>,
    pub(crate) running: BTreeMap<Key, Option<String>>,
    pub(crate) done: BTreeSet<Key>,
    pub(crate) failed: BTreeMap<Key, FailedKey>,
    pub(crate) held: Option<Held>,
    /// `Candidate::shown`.
    pub(crate) shown: bool,
    pub(crate) finished_at: Option<Instant>,
}

impl Batch {
    pub(crate) fn open(&self) -> bool {
        self.finished_at.is_none()
    }

    pub(crate) fn idle(&self) -> bool {
        self.pending.is_empty() && self.running.is_empty()
    }
}

pub(crate) struct Parts<'a> {
    pub(crate) generation: u64,
    pub(crate) resetting: bool,
    pub(crate) batches: &'a [Batch],
    pub(crate) leased: &'a HashSet<Key>,
    pub(crate) plan: &'a [Candidate],
    pub(crate) sessions: &'a HashMap<SchoolAuthProfile, Shown>,
    pub(crate) inputs: &'a Inputs,
    pub(crate) now: DateTime<Utc>,
}

pub(crate) fn label_name(dataset: Dataset) -> String {
    dataset.name().replace('.', "-")
}

/// What a failure of `kind` explains when its banner is tapped: the network
/// gone, or the school not answering. Other reasons (the school's errors, a
/// changed site, storage) have nothing a person can do beyond what the banner
/// says.
fn failure_explanation(kind: &ReadFailure) -> Option<String> {
    use ReadFailure as F;
    let key = match kind {
        F::Offline => "schoolSession.problem.network",
        F::Timeout | F::Network | F::Dns | F::Tls | F::Connect | F::Stalled | F::HostPaused => {
            "schoolSession.problem.unanswered"
        }
        _ => return None,
    };
    Some(key.to_owned())
}

/// The sentence a person sees for a failed read.
fn failure_reason(kind: &ReadFailure) -> Label {
    use ReadFailure as F;
    let key = match kind {
        F::Timeout => "timedOut",
        F::Offline => "noConnection",
        F::SignIn => "signInRequired",
        F::Storage => "notSaved",
        F::Parse => "unreadable",
        F::Network | F::Dns | F::Tls | F::Connect => "unreachable",
        F::Stalled => "interrupted",
        F::TooLarge => "tooLarge",
        F::HostPaused => "paused",
        F::Cancelled => "cancelled",
        F::Http(500..) => "serverFailed",
        F::Http(300..=399) => "serverRedirected",
        F::Http(_) => "serverRefused",
        // The kind stays in diagnostics; the person sees a plain sentence.
        F::Stopped
        | F::Superseded
        | F::NotEnrolled
        | F::Unsupported
        | F::InvalidKey
        | F::Sesskey
        | F::Token
        | F::Unavailable
        | F::Partial
        | F::Moodle(_)
        | F::Unknown => "unknownCode",
    };
    Label {
        key: format!("syncStatus.failure.{key}"),
        args: match kind {
            F::Http(status) => json!({ "status": status.to_string() }),
            _ => json!({}),
        },
    }
}

/// What a run is reading now. The catalogs print `title`; a 教務Web page has
/// none and is named by its page key, and any other key without a title is
/// left out rather than shown as an identifier.
fn current_label(dataset: Dataset, key: &str, title: Option<&str>) -> Option<Label> {
    match title {
        Some(title) => Some(Label {
            key: format!("sync.current.{}", label_name(dataset)),
            args: json!({ "title": title, "key": key }),
        }),
        None if dataset == Dataset::KyomuPage
            && app_rules::school::kyomu::PAGES
                .iter()
                .any(|page| page.kind == key) =>
        {
            Some(Label {
                key: format!("syncStatus.kyomuPage.{key}"),
                args: json!({}),
            })
        }
        None => None,
    }
}

/// The most common error kind, the count and the earliest retry.
fn failure<'a>(
    failed: impl Iterator<Item = (&'a ReadFailure, Option<DateTime<Utc>>)>,
) -> Option<SyncFailure> {
    let mut kinds: BTreeMap<&ReadFailure, u32> = BTreeMap::new();
    let mut retry_at: Option<DateTime<Utc>> = None;
    let mut count = 0u32;
    for (kind, retry) in failed {
        count = count.saturating_add(1);
        *kinds.entry(kind).or_default() += 1;
        if let Some(retry) = retry {
            retry_at = Some(retry_at.map_or(retry, |current| current.min(retry)));
        }
    }
    let kind = kinds
        .into_iter()
        .max_by_key(|(_, count)| *count)
        .map(|(kind, _)| kind)?;
    Some(SyncFailure {
        reason: failure_reason(kind),
        explanation: failure_explanation(kind),
        kind: kind.to_string(),
        keys_failed: count,
        retry_at,
        detail: None,
    })
}

/// `grades: <reason>`, one line a failed page. Only 教務Web: its keys name
/// pages a person can recognize and quote, the others are ids. The reason is
/// what the page's reader said, or the kind of any other failure, whose own
/// words (an address, a store path) are for the log.
fn failed_pages(dataset: Dataset, failed: &BTreeMap<Key, FailedKey>) -> Option<String> {
    if dataset != Dataset::KyomuPage || failed.is_empty() {
        return None;
    }
    let lines: Vec<String> = failed
        .iter()
        .map(|(key, failed)| match failed.kind {
            ReadFailure::Parse => format!("{}: {}", key.key, failed.reason),
            ref kind => format!("{}: {kind}", key.key),
        })
        .collect();
    Some(lines.join("\n"))
}

fn count(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

fn year(value: &str) -> Option<u16> {
    value
        .parse::<u16>()
        .ok()
        .filter(|year| (1000..=9999).contains(year) && year.to_string() == value)
}

fn course_id(value: &str) -> Option<u64> {
    value
        .parse::<u64>()
        .ok()
        .filter(|id| *id > 0 && id.to_string() == value)
}

fn retry_scope(key: &Key, run_scope: Option<&str>) -> Option<Scope> {
    match key.dataset {
        Dataset::LmsEnrolment | Dataset::LmsDeadlines
            if run_scope.is_none() && key.key == "all" =>
        {
            Some(Scope::Site {
                site: SchoolSite::ScienceLms,
            })
        }
        Dataset::LmsCourse | Dataset::LmsAssign => {
            let id = course_id(&key.key)?;
            if run_scope.is_some_and(|scope| course_id(scope) != Some(id)) {
                return None;
            }
            Some(Scope::Course { lms_course_id: id })
        }
        Dataset::LmsHistory if run_scope.is_none() => {
            let (raw_year, raw_month) = key.key.split_once('-')?;
            let year = year(raw_year)?;
            let month = raw_month
                .parse::<u8>()
                .ok()
                .filter(|month| (1..=12).contains(month) && format!("{month:02}") == raw_month)?;
            Some(Scope::LmsHistory { year, month })
        }
        Dataset::KyomuPage
            if run_scope.is_none()
                && app_rules::school::kyomu::PAGES
                    .iter()
                    .any(|page| page.kind == key.key) =>
        {
            Some(Scope::Site {
                site: SchoolSite::Kyomu,
            })
        }
        Dataset::Reference
            if run_scope.is_none()
                && app_rules::freshness::reference::parse_key(&key.key).is_some() =>
        {
            Some(Scope::References)
        }
        // A finder's catalog run (`keys::catalog_keys`) retries as one.
        Dataset::Reference => Some(Scope::Catalog {
            year: year(run_scope?)?,
        }),
        _ => None,
    }
}

fn retry_plan(scopes: impl IntoIterator<Item = Scope>) -> Option<RetryPlan> {
    let mut unique = Vec::new();
    for scope in scopes {
        if !unique.contains(&scope) {
            unique.push(scope);
        }
    }
    (!unique.is_empty()).then_some(RetryPlan { scopes: unique })
}

pub(crate) fn run_view(batch: &Batch) -> RunView {
    let dataset = batch.group.dataset;
    let total = batch.pending.len() + batch.running.len() + batch.done.len() + batch.failed.len();
    RunView {
        run: batch.run.clone(),
        dataset: dataset.name().into(),
        label: Label {
            key: format!("sync.run.{}", label_name(dataset)),
            args: json!({ "term": batch.group.term, "scope": batch.group.scope }),
        },
        priority: batch.priority,
        done: count(batch.done.len()),
        total: Some(count(total)),
        current: batch
            .running
            .iter()
            .next()
            .and_then(|(key, title)| current_label(dataset, &key.key, title.as_deref())),
        scope: batch.group.scope.clone(),
        retry: batch
            .failed
            .keys()
            .map(|key| {
                (key.dataset == dataset)
                    .then(|| retry_scope(key, batch.group.scope.as_deref()))
                    .flatten()
            })
            .collect::<Option<Vec<_>>>()
            .and_then(retry_plan),
        held: batch.held.clone(),
        failure: failure(
            batch
                .failed
                .values()
                .map(|failed| (&failed.kind, failed.retry)),
        )
        .map(|failure| SyncFailure {
            detail: failed_pages(dataset, &batch.failed),
            ..failure
        }),
    }
}

struct Source {
    name: &'static str,
    datasets: &'static [Dataset],
    /// The datasets whose newest read is the source's "last updated".
    updated_by: &'static [Dataset],
    profile: Option<SchoolAuthProfile>,
}

const SOURCES: [Source; 3] = [
    Source {
        name: "lms",
        datasets: &[
            Dataset::LmsEnrolment,
            Dataset::LmsDeadlines,
            Dataset::LmsCourse,
            Dataset::LmsAssign,
            Dataset::LmsHistory,
        ],
        updated_by: &[Dataset::LmsEnrolment, Dataset::LmsDeadlines],
        profile: Some(SchoolAuthProfile::Science),
    },
    Source {
        name: "kyomu",
        datasets: &[Dataset::KyomuPage],
        updated_by: &[Dataset::KyomuPage],
        profile: Some(SchoolAuthProfile::TokyoTech),
    },
    Source {
        name: "references",
        datasets: &[Dataset::Reference],
        updated_by: &[Dataset::Reference],
        profile: None,
    },
];

fn source_view(source: &Source, parts: &Parts<'_>) -> SourceView {
    let states = || {
        parts
            .inputs
            .states
            .iter()
            .filter(|(key, _)| source.datasets.contains(&key.dataset))
    };
    let updated_by = || states().filter(|(key, _)| source.updated_by.contains(&key.dataset));
    let last_updated = updated_by().filter_map(|(_, state)| state.fetched_at).max();
    let last_changed = updated_by().filter_map(|(_, state)| state.changed_at).max();
    let running = parts
        .leased
        .iter()
        .any(|key| source.datasets.contains(&key.dataset));
    // As a run's summary: a source with a key running or ready to run is
    // not waiting, whatever its other keys wait for. A key waiting for
    // another of the same source says nothing about the source; its run
    // shows the wait.
    let planned = || {
        parts
            .plan
            .iter()
            .filter(|candidate| source.datasets.contains(&candidate.key.dataset))
    };
    let ready = planned().any(|candidate| candidate.held.is_none());
    let held = if running || ready {
        None
    } else {
        planned().find_map(|candidate| {
            candidate
                .held
                .clone()
                .filter(|held| *held != Held::Prerequisite)
        })
    };
    let shown = source
        .profile
        .and_then(|profile| parts.sessions.get(&profile));
    let session = shown.map(|shown| shown.state);
    let maintenance = shown.and_then(|shown| shown.maintenance.clone());
    // What failed before the school closed the site waits with the rest.
    let backing_off = |state: &KeyState| maintenance.is_none() && backing_off(state, parts.now);
    let failure = failure(
        states()
            .map(|(_, state)| state)
            .filter(|state| backing_off(state))
            .map(failed_read),
    );
    let mut failed_keys: Vec<_> = states()
        .filter(|(_, state)| backing_off(state))
        .map(|(key, _)| key)
        .collect();
    failed_keys.sort_unstable();
    let status = decide(&StatusFacts {
        resetting: parts.resetting,
        checking: running || ready,
        maintenance: maintenance.as_deref(),
        session,
        held: held.as_ref(),
        failure: failure.as_ref(),
        checked_at: last_updated,
        changed_at: last_changed,
        ..StatusFacts::default()
    });
    SourceView {
        source: source.name.into(),
        last_updated,
        running,
        held,
        failure,
        retry: retry_plan(
            failed_keys
                .into_iter()
                .filter_map(|key| retry_scope(key, None)),
        ),
        session,
        maintenance,
        status,
    }
}

/// A failed read still waiting for its retry.
fn backing_off(state: &KeyState, now: DateTime<Utc>) -> bool {
    state.failures > 0 && state.next_eligible.is_some_and(|at| at > now)
}

fn failed_read(state: &KeyState) -> (&ReadFailure, Option<DateTime<Utc>>) {
    (
        state.last_error.as_ref().unwrap_or(&ReadFailure::Unknown),
        state.next_eligible,
    )
}

/// Each official dataset's row: its own key's freshness and plan.
fn reference_status(
    subscription: &app_rules::freshness::reference::Subscription,
    parts: &Parts<'_>,
) -> ReferenceStatus {
    let key = subscription.key();
    let state = key.as_ref().and_then(|key| parts.inputs.states.get(key));
    let planned = || {
        parts
            .plan
            .iter()
            .filter(|candidate| Some(&candidate.key) == key.as_ref())
    };
    let checking = key.as_ref().is_some_and(|key| parts.leased.contains(key))
        || planned().any(|candidate| candidate.held.is_none());
    let held = planned().find_map(|candidate| candidate.held.clone());
    let failure = failure(
        state
            .filter(|state| backing_off(state, parts.now))
            .map(failed_read)
            .into_iter(),
    );
    ReferenceStatus {
        kind: subscription.kind.into(),
        year: subscription.year,
        status: decide(&StatusFacts {
            followed: subscription.enabled,
            has_year: subscription.year.is_some(),
            resetting: parts.resetting,
            checking,
            held: held.as_ref(),
            failure: failure.as_ref(),
            checked_at: state.and_then(|state| state.fetched_at),
            changed_at: state.and_then(|state| state.changed_at),
            ..StatusFacts::default()
        }),
    }
}

fn account_wait(held: Option<&Held>) -> Option<SchoolAuthProfile> {
    match held {
        Some(Held::Account {
            profile,
            wait: AccountWait::Person,
        }) => Some(*profile),
        _ => None,
    }
}

fn attention(parts: &Parts<'_>, runs: &[RunView], sources: &[SourceView]) -> SyncAttention {
    if parts.resetting {
        return SyncAttention {
            primary: Some(SyncWork::Resetting),
            problem: None,
            busy: true,
        };
    }
    let mut ranked: Vec<_> = runs.iter().collect();
    ranked.sort_by_key(|run| std::cmp::Reverse(run.priority));
    let active = ranked
        .iter()
        .copied()
        .find(|run| run.held.is_none() && run.failure.is_none());
    let foreground_held = ranked
        .iter()
        .copied()
        .filter(|run| run.priority != Priority::Background);
    let foreground_account = foreground_held
        .clone()
        .find_map(|run| account_wait(run.held.as_ref()));
    let account = foreground_account
        .or_else(|| {
            ranked
                .iter()
                .find_map(|run| account_wait(run.held.as_ref()))
        })
        .or_else(|| {
            sources
                .iter()
                .find_map(|source| account_wait(source.held.as_ref()))
        });
    let problem = account
        .map(|profile| {
            let session = parts.sessions.get(&profile);
            SyncAttentionProblem::Account {
                profile,
                presentation: session.map(|session| session.presentation.clone()),
            }
        })
        .or_else(|| {
            ranked.iter().find_map(|run| {
                Some(SyncAttentionProblem::RunFailed {
                    dataset: run.dataset.clone(),
                    failure: run.failure.clone()?,
                    retry: run.retry.clone(),
                })
            })
        })
        .or_else(|| {
            sources.iter().find_map(|source| {
                Some(SyncAttentionProblem::SourceFailed {
                    source: source.source.clone(),
                    failure: source.failure.clone()?,
                    retry: source.retry.clone(),
                })
            })
        });
    let busy = active.is_some_and(|run| run.priority != Priority::Background);
    let active_work = |run: &RunView| SyncWork::Active {
        run: run.run.clone(),
    };
    let held_work = |run: &RunView| SyncWork::Held {
        run: run.run.clone(),
    };
    let closed = sources.iter().find(|source| source.maintenance.is_some());
    // A host paused by maintenance is said as the maintenance.
    let waits = |run: &RunView| match run.held {
        Some(Held::HostPaused { .. }) => closed.is_none(),
        ref held => held.is_some(),
    };
    let primary = active
        .filter(|_| busy)
        .map(active_work)
        .or_else(|| foreground_account.map(|_| SyncWork::Problem))
        .or_else(|| {
            foreground_held
                .clone()
                .find(|run| waits(run))
                .map(held_work)
        })
        .or_else(|| active.map(active_work))
        .or_else(|| problem.as_ref().map(|_| SyncWork::Problem))
        .or_else(|| {
            closed.map(|source| SyncWork::Maintenance {
                source: source.source.clone(),
            })
        })
        .or_else(|| ranked.iter().copied().find(|run| waits(run)).map(held_work));
    SyncAttention {
        primary,
        problem,
        busy,
    }
}

pub(crate) fn build(parts: Parts<'_>) -> SyncSnapshot {
    let runs: Vec<_> = parts
        .batches
        .iter()
        .filter(|batch| batch.shown)
        .map(run_view)
        .collect();
    let sources: Vec<_> = SOURCES
        .iter()
        .map(|source| source_view(source, &parts))
        .collect();
    let attention = attention(&parts, &runs, &sources);
    let references = parts
        .inputs
        .subscriptions
        .iter()
        .map(|subscription| reference_status(subscription, &parts))
        .collect();
    SyncSnapshot {
        generation: parts.generation,
        resetting: parts.resetting,
        runs,
        sources,
        references,
        attention,
    }
}
