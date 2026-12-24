//! What an agent may know of an account being set up: how far the app's form
//! is and how the last Connect ended. In memory only.
use crate::{
    account_setup::{MatrixStage, OtpEntry, SetupProgress},
    Core,
};
use app_infra::clock;
use app_school::{
    browser::{SchoolBrowserEngine, SchoolOtpStage},
    session::{
        auth::{SchoolAuthError, SchoolAuthProfile},
        SchoolConnectOutcome, SchoolSignInProblemKind,
    },
};
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Letters in a row of the Matrix card.
const MATRIX_COLUMNS: u8 = 10;

/// Every field is a fact an agent may read: none can hold a username, a
/// secret, a letter or an image.
#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SetupReport {
    science: AccountReport,
    tokyo_tech: AccountReport,
    /// How the last replacement of the school's OTP setup stands. After
    /// `unknown` the school's setting may have changed: the person checks it
    /// on the portal first. After `save-failed` they retry saving in the app.
    /// Null once the person closed it.
    otp_reset: Option<SchoolOtpStage>,
}

#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "camelCase")]
struct AccountReport {
    /// Nobody can connect before this, RFC 3339: the school limits sign-ins,
    /// or too many failed.
    #[schemars(with = "Option<String>")]
    blocked_until: Option<DateTime<Utc>>,
    /// The last Connect since the app started.
    last_connect: Option<LastConnect>,
    /// What the person has entered in the app's form so far.
    form: Form,
}

#[derive(Clone, Deserialize, JsonSchema, Serialize)]
struct LastConnect {
    outcome: ConnectEnd,
    reason: Option<SchoolSignInProblemKind>,
    /// RFC 3339.
    #[schemars(with = "String")]
    at: DateTime<Utc>,
}

#[derive(Clone, Copy, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "kebab-case")]
enum ConnectEnd {
    /// The only one that saved anything.
    Connected,
    Refused,
    /// The school wants the person on its own page.
    NeedsWeb,
    Unreachable,
    NotSaved,
    Stopped,
    /// The app could not use what was entered or read what is saved; it says
    /// why on screen.
    Failed,
}

impl LastConnect {
    fn of(ended: &Result<SchoolConnectOutcome, SchoolAuthError>) -> Self {
        let (outcome, reason) = match ended {
            Ok(SchoolConnectOutcome::Connected { .. }) => (ConnectEnd::Connected, None),
            Ok(SchoolConnectOutcome::Refused { reason, .. }) => {
                (ConnectEnd::Refused, Some(*reason))
            }
            Ok(SchoolConnectOutcome::NeedsWeb { reason, .. }) => {
                (ConnectEnd::NeedsWeb, Some(*reason))
            }
            Ok(SchoolConnectOutcome::Unreachable { .. }) => (ConnectEnd::Unreachable, None),
            Ok(SchoolConnectOutcome::NotSaved { .. }) => (ConnectEnd::NotSaved, None),
            Ok(SchoolConnectOutcome::Stopped { .. }) => (ConnectEnd::Stopped, None),
            Err(_) => (ConnectEnd::Failed, None),
        };
        Self {
            outcome,
            reason,
            at: clock::now(),
        }
    }
}

#[derive(Deserialize, JsonSchema, Serialize)]
struct Form {
    username: bool,
    password: bool,
    otp: OtpEntry,
    matrix: Matrix,
}

#[derive(Deserialize, JsonSchema, Serialize)]
struct Matrix {
    stage: MatrixStage,
    /// Cells read or filled in, of 70.
    cells: u8,
    /// Cells the scan is unsure of, such as B3: the person compares them
    /// with the card.
    unsure: Vec<String>,
}

impl From<SetupProgress> for Form {
    fn from(progress: SetupProgress) -> Self {
        let cell = |index: u8| {
            let column = char::from(b'A' + index % MATRIX_COLUMNS);
            format!("{column}{}", index / MATRIX_COLUMNS + 1)
        };
        Self {
            username: progress.username,
            password: progress.password,
            otp: progress.otp,
            matrix: Matrix {
                stage: progress.matrix.stage,
                cells: progress.matrix.cells,
                unsure: progress.matrix.unsure.into_iter().map(cell).collect(),
            },
        }
    }
}

#[derive(Clone, Default)]
struct AccountFacts {
    progress: SetupProgress,
    last_connect: Option<LastConnect>,
}

#[derive(Default)]
struct State {
    science: AccountFacts,
    tokyo_tech: AccountFacts,
}

#[derive(Default)]
pub(crate) struct AccountSetup(Mutex<State>);

impl AccountSetup {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, profile: SchoolAuthProfile, change: impl FnOnce(&mut AccountFacts)) {
        let mut state = self.state();
        change(match profile {
            SchoolAuthProfile::Science => &mut state.science,
            SchoolAuthProfile::TokyoTech => &mut state.tokyo_tech,
        });
    }

    pub(crate) fn report(&self, profile: SchoolAuthProfile, progress: SetupProgress) {
        self.change(profile, |facts| facts.progress = progress);
    }

    pub(crate) fn connected(
        &self,
        profile: SchoolAuthProfile,
        ended: &Result<SchoolConnectOutcome, SchoolAuthError>,
    ) {
        self.change(profile, |facts| {
            facts.last_connect = Some(LastConnect::of(ended));
        });
    }
}

impl Core {
    pub(crate) fn setup_report(&self) -> SetupReport {
        let account = |profile, facts: &AccountFacts| AccountReport {
            blocked_until: self.sessions().blocked_until(profile),
            last_connect: facts.last_connect.clone(),
            form: facts.progress.clone().into(),
        };
        let state = self.account_setup.state();
        SetupReport {
            science: account(SchoolAuthProfile::Science, &state.science),
            tokyo_tech: account(SchoolAuthProfile::TokyoTech, &state.tokyo_tech),
            otp_reset: self
                .school_browser()
                .ok()
                .as_ref()
                .and_then(SchoolBrowserEngine::otp_stage),
        }
    }
}
