use super::Hold;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// One account as shells show it, derived from what Core keeps about it
/// (`identity::Identity::view`).
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "agent", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum SchoolSessionState {
    NotConfigured,
    /// Nothing stands in the way: Core signs in when it needs to.
    Normal,
    SigningIn,
    /// The school refused the saved credentials: Core does not sign in with
    /// them on its own until they change or the person retries.
    Refused,
    /// The school wants the person on its own page (an emailed code, a new
    /// password, a page Core does not know).
    NeedsWeb,
    /// No verdict (network, an unanswered sign-in, an anomaly); Core tries
    /// again after `retry_at`.
    Unavailable,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "agent", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum SchoolSignInProblemKind {
    InvalidCredentials,
    InvalidOtp,
    /// The school asks for the App one-time password and the Connect
    /// entered no OTP setup.
    OtpNeeded,
    InvalidMatrix,
    EmailOtp,
    PasswordChange,
    /// The LMS stops at its site policies until the person agrees: the
    /// credentials passed.
    LmsPolicy,
    UnknownPage,
    Network,
    /// The password went out and no answer came: counted as submitted.
    Unanswered,
    /// The school's site (教務Web, the LMS) showed its maintenance page: no
    /// verdict, and its host stays paused until the window is over.
    Maintenance,
    /// A fresh sign-in was sent straight back to the sign-in page.
    Anomaly,
    /// The system vault refused to give the saved credentials (a locked or
    /// denied keychain): nothing was sent, and it is not the network.
    CredentialStore,
    /// The school answered 429: no sign-in until `retry_at`, whoever asks.
    RateLimited,
    /// Sign-ins that submitted credentials failed too often: none until
    /// `retry_at`, whoever asks.
    TooManyAttempts,
}

impl SchoolSignInProblemKind {
    /// Nobody signs in until its hold ends, the person included (`hold`).
    pub(crate) fn holds_firm(self) -> bool {
        matches!(self, Self::RateLimited | Self::TooManyAttempts)
    }

    /// The school wants the person on its own page, not other credentials.
    pub(crate) fn needs_web(self) -> bool {
        matches!(
            self,
            Self::EmailOtp | Self::PasswordChange | Self::LmsPolicy | Self::UnknownPage
        )
    }

    /// The school accepted the credentials and stopped at a page of its own:
    /// the sign-in counts toward no hold (`hold::Failures`).
    pub(crate) fn accepted_credentials(self) -> bool {
        matches!(self, Self::LmsPolicy)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum SignInRecovery {
    Retry,
    /// The account's portal, where the school asks for the person.
    OpenSchoolPage,
    /// Science Tokyo's LMS, where the person agrees to its site policies.
    OpenLms,
    SetUpOtpOnPortal,
    FinishSignOut,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SignInPresentation {
    pub state_key: String,
    pub reason_key: Option<String>,
    pub recovery: Vec<SignInRecovery>,
    /// The time the keys name (`{{time}}`): the account signs in no earlier.
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub time: Option<DateTime<Utc>>,
    /// `Retry` is in `recovery` but does nothing until `time`: shown greyed
    /// out (a hold nobody goes through).
    pub retry_waits: bool,
}

impl SchoolSignInProblemKind {
    fn reason_key(self) -> &'static str {
        match self {
            Self::InvalidCredentials => "failure.theIDOrPasswordWas",
            Self::InvalidOtp => "schoolSession.problem.invalidOtp",
            Self::OtpNeeded => "schoolSession.problem.otpNeeded",
            Self::InvalidMatrix => "failure.theMatrixAnswerWasNot",
            Self::EmailOtp => "schoolSession.problem.emailOtp",
            Self::PasswordChange => "schoolSession.problem.passwordChange",
            Self::LmsPolicy => "schoolSession.problem.lmsPolicy",
            Self::UnknownPage => "schoolSession.problem.unknownPage",
            Self::Network => "schoolSession.problem.network",
            Self::Unanswered => "schoolSession.problem.unanswered",
            Self::Maintenance => "schoolSession.problem.maintenance",
            Self::Anomaly => "schoolSession.problem.anomaly",
            Self::CredentialStore => "schoolSession.problem.credentialStore",
            Self::RateLimited => "schoolSession.problem.rateLimited",
            Self::TooManyAttempts => "schoolSession.problem.failurePause",
        }
    }

    pub(super) fn page_recovery(self) -> Option<SignInRecovery> {
        match self {
            Self::EmailOtp => Some(SignInRecovery::SetUpOtpOnPortal),
            Self::LmsPolicy => Some(SignInRecovery::OpenLms),
            Self::PasswordChange | Self::UnknownPage => Some(SignInRecovery::OpenSchoolPage),
            _ => None,
        }
    }
}

impl SignInPresentation {
    pub(super) fn new(
        state_key: &str,
        reason: Option<SchoolSignInProblemKind>,
        recovery: impl IntoIterator<Item = SignInRecovery>,
    ) -> Self {
        Self {
            state_key: state_key.into(),
            reason_key: reason.map(|kind| kind.reason_key().into()),
            recovery: recovery.into_iter().collect(),
            time: None,
            retry_waits: false,
        }
    }

    /// `retry_at`: the account signs in no earlier.
    pub fn for_profile(
        state: SchoolSessionState,
        reason: Option<SchoolSignInProblemKind>,
        retry_at: Option<DateTime<Utc>>,
        sign_out_pending: bool,
    ) -> Self {
        use SchoolSessionState::*;
        use SignInRecovery::*;
        if sign_out_pending {
            return Self::new("schoolSession.state.signOutPending", None, [FinishSignOut]);
        }
        let page = reason.and_then(SchoolSignInProblemKind::page_recovery);
        let (key, retry) = match state {
            NotConfigured => ("common.notConnected", None),
            Normal => ("schoolSession.state.normal", None),
            SigningIn => ("common.signingIn", None),
            Refused => ("schoolSession.state.refused", Some(Retry)),
            NeedsWeb if page == Some(SetUpOtpOnPortal) => ("schoolSession.state.otpNotSetUp", None),
            NeedsWeb => ("schoolSession.state.needsWeb", Some(Retry)),
            Unavailable => match reason {
                Some(kind) if kind.holds_firm() => (firm_key(kind), Some(Retry)),
                _ if retry_at.is_some() => ("schoolSession.state.unavailableRetry", Some(Retry)),
                _ => ("schoolSession.state.unavailable", Some(Retry)),
            },
        };
        Self {
            time: retry_at.filter(|_| state == Unavailable),
            retry_waits: state == Unavailable
                && reason.is_some_and(SchoolSignInProblemKind::holds_firm),
            ..Self::new(key, reason, page.into_iter().chain(retry))
        }
    }
}

fn firm_key(kind: SchoolSignInProblemKind) -> &'static str {
    match kind {
        SchoolSignInProblemKind::RateLimited => "schoolSession.state.rateLimited",
        _ => "schoolSession.state.failurePause",
    }
}

/// Why an account is not signed in. A refusal is kept with the credentials
/// it is about (`auth`'s refusal record), so a relaunch never sends
/// a refused password again.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SchoolSignInProblem {
    pub kind: SchoolSignInProblemKind,
    /// Core's short diagnostic, for logs; shells show text for `kind`.
    pub message: String,
}

/// How `Core::connect_school` ended, for the Connect form. Only `Connected`
/// saved anything: the entered credentials are the verified ones now and
/// sync to the person's other devices. Every other outcome keeps the
/// form's input.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SchoolConnectOutcome {
    Connected {
        presentation: SignInPresentation,
    },
    /// The school refused the entered credentials, OTP or Matrix.
    Refused {
        reason: SchoolSignInProblemKind,
        #[serde(rename = "refusalUnsaved")]
        refusal_unsaved: bool,
        presentation: SignInPresentation,
    },
    /// The school wants the person on its own page.
    NeedsWeb {
        reason: SchoolSignInProblemKind,
        #[serde(rename = "refusalUnsaved")]
        refusal_unsaved: bool,
        presentation: SignInPresentation,
    },
    /// No verdict: offline, the network, out of time.
    Unreachable {
        presentation: SignInPresentation,
    },
    /// The school accepted the credentials and the vault did not save them.
    NotSaved {
        presentation: SignInPresentation,
    },
    /// A newer Connect, a sign-out or a reset stopped it.
    Stopped {
        presentation: SignInPresentation,
    },
}

impl SchoolConnectOutcome {
    pub(super) fn stopped() -> Self {
        Self::Stopped {
            presentation: SignInPresentation::new("schoolSession.connect.stopped", None, []),
        }
    }

    /// A hold nobody goes through stopped it: nothing was sent.
    pub(super) fn held(hold: &Hold) -> Self {
        Self::Unreachable {
            presentation: SignInPresentation {
                time: Some(hold.until),
                ..SignInPresentation::new(firm_key(hold.problem.kind), Some(hold.problem.kind), [])
            },
        }
    }

    /// No verdict. A maintenance window is its own line: the site's notice
    /// and its end already show with the account's session.
    pub(super) fn unreachable(reason: Option<SchoolSignInProblemKind>) -> Self {
        let presentation = match reason {
            Some(SchoolSignInProblemKind::Maintenance) => {
                SignInPresentation::new("schoolSession.connect.maintenance", None, [])
            }
            _ => SignInPresentation::new("schoolSession.connect.unreachable", reason, []),
        };
        Self::Unreachable { presentation }
    }
}

#[cfg(test)]
#[path = "../tests/school__session__presentation.rs"]
mod tests;
