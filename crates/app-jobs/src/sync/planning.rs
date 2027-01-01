//! What the planner decides from while Core runs, and how the shells' presses
//! and each finished read change it.
use super::{
    hints::Target,
    presses::{Asked, INTENT_LIFETIME},
    record::Written,
};
use crate::{
    engine::Lease,
    school::{
        holds::{Credentials, Facts, Held, Holds, Waited},
        inputs::Inputs,
        keys::{self, Lane},
        planner::{Candidate, Planner},
        KeyEnd, View,
    },
};
use app_rules::freshness::{Dataset, Key};
use chrono::{DateTime, Utc};
use std::{
    collections::{HashMap, HashSet},
    time::Instant,
};

/// What the planner decides from, under the engine's lock.
#[derive(Default)]
pub(crate) struct Planning {
    pub(super) facts: Facts,
    pub(super) inputs: Inputs,
    pub(super) opens: HashMap<View, Instant>,
    pub(super) requests: Vec<(Target, Instant)>,
    /// An LMS refresh waits for its course list before naming its courses.
    pub(super) follow_lms: Option<Instant>,
}

/// What [`Planning::plan`] found.
pub(super) struct Plan {
    /// Every due key that is not leased, in lease order.
    pub(super) candidates: Vec<Candidate>,
    /// When the plan next changes by time alone.
    pub(super) next: Option<DateTime<Utc>>,
    /// The same with the app out of front: when an OS background
    /// opportunity would next find a key due.
    pub(super) background: Option<DateTime<Utc>>,
}

/// One finished read, to fold into what the planner decides from.
pub(super) struct Ended<'a> {
    pub(super) lease: &'a Lease,
    pub(super) end: &'a KeyEnd,
    pub(super) written: &'a Written,
    pub(super) plan: &'a [Candidate],
    /// The facts now; the read may have ended under older ones.
    pub(super) credentials: &'a Credentials,
}

impl Planning {
    /// Takes `inputs` in and names the keys asked for by hand since the last
    /// evaluation.
    pub(super) fn take_in(
        &mut self,
        inputs: Inputs,
        at: Instant,
        now: DateTime<Utc>,
    ) -> Vec<Asked> {
        self.inputs = inputs;
        self.opens
            .retain(|_, opened| at.saturating_duration_since(*opened) < INTENT_LIFETIME);
        let mut asked = Vec::new();
        for (target, at) in std::mem::take(&mut self.requests) {
            asked.extend(target.keys(&self.inputs, at, now));
            if target.reads_lms_list() {
                self.follow_lms = Some(at);
            }
        }
        asked
    }

    /// What is due besides the `leased` keys. `manual` holds the keys wanted
    /// by hand, each with its scope.
    pub(super) fn plan(
        &mut self,
        credentials: &Credentials,
        manual: &HashMap<Key, Option<String>>,
        leased: &HashSet<Key>,
        now: DateTime<Utc>,
    ) -> Plan {
        self.facts.paused.retain(|_, until| *until > now);
        // A wait seen under facts that moved since holds nothing. One a read
        // settled after these facts were read is newer, and stays.
        self.facts
            .waited
            .retain(|_, waited| waited.version >= credentials.version);
        let opens: Vec<View> = self.opens.keys().cloned().collect();
        let planner = Planner {
            inputs: &self.inputs,
            opens: &opens,
            manual,
            now,
        };
        let candidates = planner.plan(&self.facts, credentials, leased);
        let foreground = self.facts.presence.foreground;
        let next = planner.next_due(foreground, &candidates);
        // The shell hands the OS the directive it holds when it leaves the
        // front, before Core hears of it.
        let background = if foreground {
            planner.next_due(false, &candidates)
        } else {
            next
        };
        Plan { candidates, next, background }
    }

    /// Why a planned key may not be leased after all, asked again at that
    /// moment.
    pub(super) fn hold(
        &self,
        candidate: &Candidate,
        credentials: &Credentials,
        now: DateTime<Utc>,
    ) -> Option<Held> {
        let holds = Holds {
            inputs: &self.inputs,
            facts: &self.facts,
            credentials,
            now,
        };
        holds.hold(&candidate.key, candidate.priority, candidate.depth)
    }

    /// Why a one-off read queued for `lane` may not run after all.
    #[cfg(feature = "agent")]
    pub(super) fn lane_hold(&self, lane: Lane, now: DateTime<Utc>) -> Option<Held> {
        crate::school::holds::request_hold(lane, None, &self.facts, None, now)
    }

    /// Folds a finished read in; whether the plan must be made again now.
    pub(super) fn settle(&mut self, ended: Ended<'_>) -> bool {
        let Ended {
            lease,
            end,
            written,
            plan,
            credentials,
        } = ended;
        let key = &lease.key;
        match &written.after {
            Some(after) => {
                self.inputs.states.insert(key.clone(), after.clone());
            }
            None => {
                if !matches!(end, KeyEnd::Stale) {
                    self.inputs.states.remove(key);
                }
            }
        }
        if let Some((beside, after)) = &written.beside {
            self.inputs.states.insert(beside.clone(), after.clone());
        }
        let mut replan = match end {
            KeyEnd::Done { .. } => {
                self.facts
                    .paused
                    .remove(Lane::of(key.dataset).host().name());
                // Keys held for this one (`keys::prerequisite`) are due now.
                plan.iter()
                    .any(|candidate| keys::prerequisite(&candidate.key).as_ref() == Some(key))
            }
            // Decided under the facts in force now: this key at this depth is
            // not leased again until they move. Other keys wait only by the
            // facts themselves.
            KeyEnd::Blocked { profile, wait, version, .. } if *version == credentials.version => {
                log::info!(target: "app_jobs::sync", "{key} ended waiting for {profile:?} ({wait:?}) at credential version {version}");
                self.facts.waited.insert(
                    (key.clone(), lease.depth),
                    Waited {
                        version: *version,
                        held: Held::Account {
                            profile: *profile,
                            wait: wait.clone(),
                        },
                    },
                );
                true
            }
            // The facts moved since the sessions decided (a Connect or Retry
            // landed meanwhile): the verdict is stale, only its run is kept.
            KeyEnd::Blocked { profile, version, .. } => {
                log::info!(target: "app_jobs::sync", "{key} ended waiting for {profile:?} at credential version {version}, now {}; not held", credentials.version);
                true
            }
            KeyEnd::Offline { .. } => true,
            // The stored course list changed under the read: plan from it again.
            KeyEnd::NotEnrolled { .. } => true,
            KeyEnd::HostPaused { host, until, .. } => {
                self.facts.paused.insert(host, *until);
                true
            }
            KeyEnd::Failed { .. } | KeyEnd::Cancelled { .. } | KeyEnd::Stale => false,
        };
        if key.dataset == Dataset::LmsEnrolment
            && !matches!(end, KeyEnd::Cancelled { .. } | KeyEnd::Stale)
        {
            if let Some(at) = self.follow_lms.take() {
                self.requests.push((Target::LmsCurrentCourses, at));
            }
            // New courses bring new keys.
            replan = true;
        }
        replan
    }
}
