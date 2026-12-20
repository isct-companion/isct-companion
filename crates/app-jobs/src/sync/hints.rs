//! What shells and the school pages tell the sync, as engine facts and keys
//! asked for by hand.
use super::{
    super::{
        engine::guard,
        school::{
            inputs::Inputs,
            keys::{current_course_keys, scope_keys},
            Hint, Scope, View,
        },
    },
    presses::Asked,
    PlanEngine, PlanHints,
};
use app_rules::freshness::{Dataset, Key};
use app_rules::school::site::SchoolSite;
use app_school::session::auth::SchoolAuthProfile;
use app_school::session::Network;
use app_school::session::SchoolSessionSnapshot;
use chrono::{DateTime, Utc};
use std::time::Instant;

/// Something asked for by hand, until an evaluation names its keys.
pub(super) enum Target {
    Scope(Scope),
    /// The current-term courses of an LMS refresh, once its course list
    /// was read.
    LmsCurrentCourses,
    /// What the person may have changed on a school page of `0`'s account:
    /// the registered and declared courses after the 教務 web page, where
    /// registration happens (`d/wdhvm1`), a course's assignments after a page
    /// that hands work in. Each key with the resource revision a read must
    /// have been leased at.
    Confirmation(SchoolAuthProfile, Vec<(Key, u64)>),
}

impl Target {
    pub(super) fn keys(&self, inputs: &Inputs, at: Instant, now: DateTime<Utc>) -> Vec<Asked> {
        let press = |(key, scope)| Asked {
            key,
            scope,
            at,
            after: None,
        };
        match self {
            Self::Scope(scope) => scope_keys(scope, inputs, now)
                .into_iter()
                .map(press)
                .collect(),
            Self::LmsCurrentCourses => current_course_keys(inputs, now)
                .into_iter()
                .map(|key| press((key, None)))
                .collect(),
            Self::Confirmation(profile, keys) if inputs.configured(*profile) => keys
                .iter()
                .map(|(key, revision)| Asked {
                    key: key.clone(),
                    scope: None,
                    at,
                    after: Some(*revision),
                })
                .collect(),
            Self::Confirmation(..) => Vec::new(),
        }
    }

    pub(super) fn reads_lms_list(&self) -> bool {
        matches!(
            self,
            Self::Scope(Scope::Everything)
                | Self::Scope(Scope::Site {
                    site: SchoolSite::ScienceLms
                })
        )
    }
}

impl PlanHints {
    pub(crate) fn send(&self, hint: Hint) {
        if let Some(engine) = self.engine() {
            engine.hint(hint);
        }
    }

    /// The person left the 教務 web page: what they registered or declared
    /// there is read again at once (`d/wdhvm1`).
    pub fn kyomu_web_left(&self) {
        if let Some(engine) = self.engine() {
            let keys = ["registrations", "declared"].map(|page| Key::new(Dataset::KyomuPage, page));
            engine.confirm(SchoolAuthProfile::TokyoTech, keys.into());
        }
    }

    /// The person left a page that hands work in to `lms_course_id`: its
    /// assignments' states are read again at once.
    pub fn hand_in_left(&self, lms_course_id: u64) {
        if let Some(engine) = self.engine() {
            let key = Key::lms_assignments(lms_course_id);
            engine.confirm(SchoolAuthProfile::Science, vec![key]);
        }
    }

    /// Folds a session change into the sync snapshot.
    pub fn observe(&self, snapshot: &SchoolSessionSnapshot) {
        if let Some(engine) = self.engine() {
            engine.observe(snapshot);
        }
    }
}

impl PlanEngine {
    /// Reads `keys` again after the person used the school's own page. What
    /// they did there is a write to the school's data: a read leased before
    /// now neither commits nor answers it.
    fn confirm(&self, profile: SchoolAuthProfile, keys: Vec<Key>) {
        let revisions = self.bump_resources(&keys);
        let keys = keys.into_iter().zip(revisions).collect();
        self.request(Target::Confirmation(profile, keys));
        self.wake();
    }

    fn request(&self, target: Target) {
        self.update(|state| {
            state.requests.push((target, Instant::now()));
            true
        });
    }

    /// Takes in one shell fact or intent. Never blocks on I/O.
    pub fn hint(&self, hint: Hint) {
        self.ensure_started();
        match hint {
            Hint::Foreground => self.set_foreground(true),
            Hint::Background => self.set_foreground(false),
            Hint::Suspend => self.set_suspended(true),
            Hint::Resume => self.set_suspended(false),
            Hint::Network { network } => {
                let changed = self.update(|state| {
                    let changed = state.facts.network != network;
                    state.facts.network = network;
                    changed
                });
                if changed {
                    // A way to the school that came back may probe a paused
                    // host at once (`d/kt8ts2`), instead of waiting out its
                    // pause.
                    if network != Network::Offline {
                        self.probe_paused_hosts();
                    }
                    self.wake();
                }
            }
            Hint::NetworkPath => {
                if self.probe_paused_hosts() {
                    self.wake();
                }
            }
            Hint::PowerSaver { on } => {
                let changed = self.update(|state| {
                    let changed = state.facts.power_saver != on;
                    state.facts.power_saver = on;
                    changed
                });
                if changed {
                    self.wake();
                }
            }
            Hint::Open { view } => {
                if let View::Course { lms_course_id } = &view {
                    guard(&self.job().shown).extend(
                        [Dataset::LmsCourse, Dataset::LmsAssign]
                            .map(|dataset| Key::new(dataset, lms_course_id.to_string())),
                    );
                }
                self.update(|state| {
                    state.opens.insert(view, Instant::now());
                    true
                });
                self.wake();
            }
            Hint::Refresh { scope } => {
                self.request(Target::Scope(scope));
                // A press may probe a paused host too.
                self.probe_paused_hosts();
                self.wake();
            }
        }
    }

    /// Asks the breaker of every paused host to let its probe out now, and
    /// stops holding the hosts it let through. Called outside the engine's
    /// lock: the sessions never call back under it. Returns whether any
    /// host was let through.
    fn probe_paused_hosts(&self) -> bool {
        let Some(readers) = self.job().readers() else {
            return false;
        };
        let mut paused = Vec::new();
        self.update(|state| {
            paused.extend(state.facts.paused.keys().copied());
            false
        });
        paused.retain(|host| readers.sessions.probe_early(host));
        if paused.is_empty() {
            return false;
        }
        self.update(|state| {
            for host in &paused {
                state.facts.paused.remove(host);
            }
            true
        })
    }

    /// `Hint::Refresh` without starting the driver.
    #[cfg(test)]
    pub(crate) fn refresh_for_test(&self, scope: Scope) {
        self.request(Target::Scope(scope));
    }
}
