//! Tools that help the person sign in to their school accounts in the app's
//! own form. What they type and scan stays there: a tool opens a step, and
//! `accounts_status` says how far they got.
use super::{
    reads::NoArgs,
    registry::{Level, Tool},
    setup::SetupReport,
    AgentError, Context,
};
use crate::{account_setup::SetupStep, presentation::Presentation};
use app_school::session::{SchoolSessionState, SchoolSignInProblemKind};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What an agent sees of `accounts.status`: no username, among the rest.
#[derive(Deserialize, JsonSchema, Serialize)]
pub(super) struct Accounts {
    credentials: PerAccount<Saved>,
    session: Sessions,
    setup: SetupReport,
}

#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "camelCase")]
struct PerAccount<T> {
    science: T,
    tokyo_tech: T,
}

/// Credentials the school accepted, saved on this device.
#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    saved: bool,
    has_otp: bool,
    has_matrix: bool,
}

#[derive(Deserialize, JsonSchema, Serialize)]
struct Sessions {
    profiles: PerAccount<Session>,
}

#[derive(Deserialize, JsonSchema, Serialize)]
struct Session {
    state: SchoolSessionState,
    /// The school answers `invalid-credentials` for an account it locked, too.
    problem: Option<Problem>,
}

#[derive(Deserialize, JsonSchema, Serialize)]
struct Problem {
    kind: SchoolSignInProblemKind,
}

/// The app came forward; the person goes on there.
#[derive(Serialize, JsonSchema)]
pub(super) struct Opened {
    opened: bool,
}

fn open(cx: &Context<'_>, presentation: Presentation) -> Result<Opened, AgentError> {
    cx.core.present(presentation)?;
    Ok(Opened { opened: true })
}

pub(super) struct AccountsOpen;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct OpenArgs {
    step: SetupStep,
}

impl Tool for AccountsOpen {
    const NAME: &'static str = "accounts_open";
    const DESCRIPTION: &'static str = "Bring the app forward at a step of its school account form, so the person can sign in there; otp-scan and matrix-scan turn the camera on. It returns at once; accounts_status says how far the person got. The person types, scans and presses Connect themselves. Never ask for a password, a one-time code, an OTP secret, Matrix letters or a photo of either in the chat, and tell the person not to send them. Have the OTP setup (Science Tokyo) or the Matrix (Tokyo Tech) in the form before the first Connect: three failed ones block sign-ins for ten minutes.";
    const LEVEL: Level = Level::Local;
    const ASKS: bool = true;
    const IDEMPOTENT: bool = true;
    type Args = OpenArgs;
    type Output = Opened;

    fn run(cx: &Context<'_>, OpenArgs { step }: OpenArgs) -> Result<Opened, AgentError> {
        open(cx, Presentation::AccountStep { step })
    }
}

pub(super) struct AccountsResetOtp;

impl Tool for AccountsResetOtp {
    const NAME: &'static str = "accounts_reset_otp";
    const DESCRIPTION: &'static str = "Replace the person's Science Tokyo one-time password setup at the school. The school codes in every authenticator they use now stop working for good. Only for a person who has no way to bring over the setup they have (accounts_open with otp-scan or otp-import keeps it working); say this and get their clear agreement first. The app opens the school's page, where the person signs in, then sets up and saves the new code; `setup.otpReset` in accounts_status says how it goes. Never repeat it after `unknown`.";
    const LEVEL: Level = Level::Confirmed;
    type Args = NoArgs;
    type Output = Opened;

    fn run(cx: &Context<'_>, _: NoArgs) -> Result<Opened, AgentError> {
        open(cx, Presentation::OtpReset)
    }
}
