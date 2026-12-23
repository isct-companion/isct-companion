//! What `account_setup` keeps for the tools: the step an agent asked for, the
//! progress the form reported and how the last Connect ended. In memory only.
use crate::{
    account_setup::{SetupProgress, SetupStep},
    events::{CoreEvent, EventError, EventSink},
};
use app_infra::clock;
use app_school::{
    browser::SchoolOtpStage,
    session::{auth::SchoolAuthProfile, SchoolConnectOutcome},
};
use chrono::{DateTime, Utc};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// How the account's last Connect in this run of the app ended.
#[derive(Clone, Debug)]
pub(crate) struct LastConnect {
    pub(crate) outcome: SchoolConnectOutcome,
    pub(crate) at: DateTime<Utc>,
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
    /// Where the last replacement of the school's OTP setup stands or ended.
    otp_reset: Option<SchoolOtpStage>,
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
        self.events
            .as_ref()
            .ok_or_else(|| EventError::Delivery("the app has no window".into()))?
            .emit(CoreEvent::AccountSetup)
    }

    /// The step to open, once: the event may arrive before the page listens.
    pub(crate) fn take(&self) -> Option<SetupStep> {
        self.state().asked.take()
    }

    pub(crate) fn report(&self, profile: SchoolAuthProfile, progress: SetupProgress) {
        self.state().account(profile).progress = progress;
    }

    pub(crate) fn connected(&self, profile: SchoolAuthProfile, outcome: &SchoolConnectOutcome) {
        self.state().account(profile).last_connect = Some(LastConnect {
            outcome: outcome.clone(),
            at: clock::now(),
        });
    }

    /// The enrollment the portal's page shows. The page drops one the person
    /// ended: what had not finished by then did not finish.
    pub(crate) fn enrollment(&self, stage: Option<SchoolOtpStage>) {
        let mut state = self.state();
        state.otp_reset = match (stage, state.otp_reset) {
            (Some(stage), _) => Some(stage),
            (
                None,
                Some(SchoolOtpStage::SignIn | SchoolOtpStage::Checking | SchoolOtpStage::SettingUp),
            ) => Some(SchoolOtpStage::Incomplete),
            (None, ended) => ended,
        };
    }

    pub(crate) fn facts(&self, profile: SchoolAuthProfile) -> AccountFacts {
        self.state().account(profile).clone()
    }

    pub(crate) fn otp_reset(&self) -> Option<SchoolOtpStage> {
        self.state().otp_reset
    }
}
