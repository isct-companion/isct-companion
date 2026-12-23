//! What `account_setup` keeps for the tools: the step an agent asked for, the
//! progress the form reported and how the last Connect ended. In memory only.
use crate::{
    account_setup::{SetupProgress, SetupStep},
    events::{CoreEvent, EventError, EventSink},
};
use app_infra::clock;
use app_school::session::{
    auth::{SchoolAuthError, SchoolAuthProfile},
    SchoolConnectOutcome, SchoolSignInProblemKind,
};
use chrono::{DateTime, Utc};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// How the account's last Connect in this run of the app ended.
#[derive(Clone)]
pub(crate) struct LastConnect {
    pub(crate) outcome: &'static str,
    pub(crate) reason: Option<SchoolSignInProblemKind>,
    pub(crate) at: DateTime<Utc>,
}

impl LastConnect {
    fn of(ended: &Result<SchoolConnectOutcome, SchoolAuthError>) -> Self {
        let (outcome, reason) = match ended {
            Ok(SchoolConnectOutcome::Connected { .. }) => ("connected", None),
            Ok(SchoolConnectOutcome::Refused { reason, .. }) => ("refused", Some(*reason)),
            Ok(SchoolConnectOutcome::NeedsWeb { reason, .. }) => ("needs-web", Some(*reason)),
            Ok(SchoolConnectOutcome::Unreachable { .. }) => ("unreachable", None),
            Ok(SchoolConnectOutcome::NotSaved { .. }) => ("not-saved", None),
            Ok(SchoolConnectOutcome::Stopped { .. }) => ("stopped", None),
            Err(_) => ("failed", None),
        };
        Self {
            outcome,
            reason,
            at: clock::now(),
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct AccountFacts {
    pub(crate) progress: SetupProgress,
    pub(crate) last_connect: Option<LastConnect>,
}

#[derive(Default)]
struct State {
    /// The step asked for and not opened yet; a newer one replaces it.
    asked: Option<SetupStep>,
    science: AccountFacts,
    tokyo_tech: AccountFacts,
}

impl State {
    fn account(&mut self, profile: SchoolAuthProfile) -> &mut AccountFacts {
        match profile {
            SchoolAuthProfile::Science => &mut self.science,
            SchoolAuthProfile::TokyoTech => &mut self.tokyo_tech,
        }
    }
}

pub(crate) struct AccountSetup {
    events: Option<Arc<dyn EventSink>>,
    state: Mutex<State>,
}

impl AccountSetup {
    pub(crate) fn new(events: Option<Arc<dyn EventSink>>) -> Self {
        Self {
            events,
            state: Mutex::default(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Has the app come forward and show `step`.
    pub(crate) fn open(&self, step: SetupStep) -> Result<(), EventError> {
        self.state().asked = Some(step);
        let told = match &self.events {
            Some(events) => events.emit(CoreEvent::AccountSetup),
            None => Err(EventError::Delivery("the app has no window".into())),
        };
        if told.is_err() {
            // The agent hears that nothing opened, so nothing may open later.
            self.state().asked = None;
        }
        told
    }

    /// The step to open, once: the event may arrive before the page listens.
    pub(crate) fn take(&self) -> Option<SetupStep> {
        self.state().asked.take()
    }

    pub(crate) fn report(&self, profile: SchoolAuthProfile, progress: SetupProgress) {
        self.state().account(profile).progress = progress;
    }

    pub(crate) fn connected(
        &self,
        profile: SchoolAuthProfile,
        ended: &Result<SchoolConnectOutcome, SchoolAuthError>,
    ) {
        self.state().account(profile).last_connect = Some(LastConnect::of(ended));
    }

    pub(crate) fn facts(&self, profile: SchoolAuthProfile) -> AccountFacts {
        self.state().account(profile).clone()
    }
}
