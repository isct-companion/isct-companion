//! What the status line says of the whole sync: the one thing to show first,
//! and the problem that needs a look.
use super::{snapshot::Parts, RunView, SourceView, SyncAttention, SyncAttentionProblem, SyncWork};
use crate::{engine::Priority, school::Held};
use app_school::session::{auth::SchoolAuthProfile, AccountWait};
use std::cmp::Reverse;

pub(super) fn attention(
    parts: &Parts<'_>,
    runs: &[RunView],
    sources: &[SourceView],
) -> SyncAttention {
    if parts.resetting {
        return SyncAttention {
            primary: Some(SyncWork::Resetting),
            problem: None,
            busy: true,
        };
    }
    let mut runs: Vec<_> = runs.iter().collect();
    runs.sort_by_key(|run| Reverse(run.priority));
    let shown = Shown { parts, runs, sources };
    let problem = shown.problem();
    let active = shown.active();
    SyncAttention {
        primary: shown.primary(problem.is_some()),
        problem,
        busy: active.is_some_and(is_foreground),
    }
}

/// What a snapshot shows, its runs with the most urgent first.
struct Shown<'a> {
    parts: &'a Parts<'a>,
    runs: Vec<&'a RunView>,
    sources: &'a [SourceView],
}

impl Shown<'_> {
    /// The first that applies: work someone waits for, an account or a wait in
    /// its way, any work, a problem, the school's maintenance, then a wait in
    /// the background.
    fn primary(&self, has_problem: bool) -> Option<SyncWork> {
        let active = self.active();
        let held = |run: &RunView| SyncWork::Held { run: run.run.clone() };
        if let Some(run) = active.filter(|run| is_foreground(run)) {
            return Some(SyncWork::Active { run: run.run.clone() });
        }
        if self
            .foreground()
            .any(|run| account_wait(&run.held).is_some())
        {
            return Some(SyncWork::Problem);
        }
        if let Some(run) = self.foreground().find(|run| self.waits(run)) {
            return Some(held(run));
        }
        if let Some(run) = active {
            return Some(SyncWork::Active { run: run.run.clone() });
        }
        if has_problem {
            return Some(SyncWork::Problem);
        }
        if let Some(source) = self.closed() {
            return Some(SyncWork::Maintenance { source: source.source.clone() });
        }
        let waiting = self.runs.iter().find(|run| self.waits(run));
        waiting.map(|run| held(run))
    }

    /// An account that waits for the person, else the first failure.
    fn problem(&self) -> Option<SyncAttentionProblem> {
        if let Some(profile) = self.waiting_account() {
            let session = self.parts.sessions.get(&profile);
            return Some(SyncAttentionProblem::Account {
                profile,
                presentation: session.map(|session| session.presentation.clone()),
            });
        }
        let failed_run = self.runs.iter().find_map(|run| {
            Some(SyncAttentionProblem::RunFailed {
                dataset: run.dataset.clone(),
                failure: run.failure.clone()?,
                retry: run.retry.clone(),
            })
        });
        failed_run.or_else(|| {
            self.sources.iter().find_map(|source| {
                Some(SyncAttentionProblem::SourceFailed {
                    source: source.source.clone(),
                    failure: source.failure.clone()?,
                    retry: source.retry.clone(),
                })
            })
        })
    }

    fn waiting_account(&self) -> Option<SchoolAuthProfile> {
        // Sorted by priority, the runs name what the person looks at first.
        let runs = self.runs.iter().map(|run| &run.held);
        let sources = self.sources.iter().map(|source| &source.held);
        runs.chain(sources).find_map(account_wait)
    }

    fn active(&self) -> Option<&RunView> {
        let mut runs = self.runs.iter().copied();
        runs.find(|run| run.held.is_none() && run.failure.is_none())
    }

    fn foreground(&self) -> impl Iterator<Item = &RunView> {
        self.runs.iter().copied().filter(|run| is_foreground(run))
    }

    /// The source whose site the school works on.
    fn closed(&self) -> Option<&SourceView> {
        self.sources
            .iter()
            .find(|source| source.maintenance.is_some())
    }

    /// Whether `run` waits. A host paused by maintenance is said as the
    /// maintenance.
    fn waits(&self, run: &RunView) -> bool {
        match run.held {
            Some(Held::HostPaused { .. }) => self.closed().is_none(),
            ref held => held.is_some(),
        }
    }
}

fn is_foreground(run: &RunView) -> bool {
    run.priority != Priority::Background
}

fn account_wait(held: &Option<Held>) -> Option<SchoolAuthProfile> {
    match held {
        Some(Held::Account {
            profile,
            wait: AccountWait::Person,
        }) => Some(*profile),
        _ => None,
    }
}
