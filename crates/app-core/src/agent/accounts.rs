//! Tools that help the person sign in to their school accounts in the app's
//! own form. What they type and scan stays there: a tool opens a step and
//! says how far the person got, and names no username, secret or letter.
use super::dto::wire_name;
use super::reads::NoArgs;
use super::registry::{Effect, Tool};
use super::{AgentError, Context};
use crate::account_setup::{MatrixStage, OtpEntry, SetupStep};
use app_rules::error::{CoreFailure, ErrorCode};
use app_school::session::{auth::SchoolAuthProfile, SchoolConnectOutcome, SchoolSignInProblemKind};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Letters in a row of the card.
const MATRIX_COLUMNS: u8 = 10;

pub(super) struct AccountsStatus;

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Accounts {
    science: Account,
    tokyo_tech: Account,
    /// How the last replacement of the school's OTP setup stands: sign-in
    /// (the person signs in on the school's page), checking, setting-up,
    /// saving, complete, account-mismatch, incomplete, save-failed (the
    /// person retries saving in the app), or unknown (the school's setting
    /// may have changed: the person checks it on the portal first).
    #[serde(skip_serializing_if = "Option::is_none")]
    otp_reset: Option<String>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Account {
    /// Credentials the school accepted are saved on this device.
    saved: bool,
    has_otp: bool,
    has_matrix: bool,
    /// not-configured, normal, signing-in, refused, needs-web (the school
    /// wants the person on its own page) or unavailable.
    state: String,
    /// Why, as a code. The school answers invalid-credentials for an account
    /// it locked, too.
    #[serde(skip_serializing_if = "Option::is_none")]
    problem: Option<String>,
    /// Nobody can connect before this, RFC 3339: the school limits sign-ins,
    /// or too many failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    blocked_until: Option<String>,
    /// The last Connect since the app started.
    #[serde(skip_serializing_if = "Option::is_none")]
    last_connect: Option<Connect>,
    form: Form,
}

#[derive(Serialize, JsonSchema)]
struct Connect {
    /// connected, refused, needs-web, unreachable, not-saved or stopped.
    /// Only connected saved anything.
    outcome: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    /// RFC 3339.
    at: String,
}

/// What the person has entered in the app's form so far.
#[derive(Serialize, JsonSchema)]
struct Form {
    username: bool,
    password: bool,
    otp: OtpEntry,
    matrix: Matrix,
}

#[derive(Serialize, JsonSchema)]
struct Matrix {
    stage: MatrixStage,
    /// Cells read or filled in, of 70.
    cells: u8,
    /// Cells the scan is unsure of, such as B3: the person compares them
    /// with the card.
    unsure: Vec<String>,
}

fn cell(index: u8) -> String {
    format!(
        "{}{}",
        char::from(b'A' + index % MATRIX_COLUMNS),
        index / MATRIX_COLUMNS + 1
    )
}

fn reason(outcome: &SchoolConnectOutcome) -> Option<SchoolSignInProblemKind> {
    match outcome {
        SchoolConnectOutcome::Refused { reason, .. }
        | SchoolConnectOutcome::NeedsWeb { reason, .. } => Some(*reason),
        _ => None,
    }
}

fn outcome_name(outcome: &SchoolConnectOutcome) -> &'static str {
    match outcome {
        SchoolConnectOutcome::Connected { .. } => "connected",
        SchoolConnectOutcome::Refused { .. } => "refused",
        SchoolConnectOutcome::NeedsWeb { .. } => "needs-web",
        SchoolConnectOutcome::Unreachable { .. } => "unreachable",
        SchoolConnectOutcome::NotSaved { .. } => "not-saved",
        SchoolConnectOutcome::Stopped { .. } => "stopped",
    }
}

fn accounts(cx: &Context<'_>) -> Result<Accounts, AgentError> {
    let saved = cx.auth.status().map_err(|error| CoreFailure::of(&error))?;
    let sessions = cx.sessions.snapshot();
    let account = |profile| {
        let summary = match profile {
            SchoolAuthProfile::Science => &saved.science,
            SchoolAuthProfile::TokyoTech => &saved.tokyo_tech,
        };
        let session = sessions.profile(profile);
        let facts = cx.setup.facts(profile);
        Account {
            saved: summary.saved,
            has_otp: summary.has_otp,
            has_matrix: summary.has_matrix,
            state: wire_name(&session.state),
            problem: session
                .problem
                .as_ref()
                .map(|problem| wire_name(&problem.kind)),
            blocked_until: cx
                .sessions
                .blocked_until(profile)
                .map(|until| until.to_rfc3339()),
            last_connect: facts.last_connect.map(|last| Connect {
                outcome: outcome_name(&last.outcome).into(),
                reason: reason(&last.outcome).map(|kind| wire_name(&kind)),
                at: last.at.to_rfc3339(),
            }),
            form: Form {
                username: facts.progress.username,
                password: facts.progress.password,
                otp: facts.progress.otp,
                matrix: Matrix {
                    stage: facts.progress.matrix.stage,
                    cells: facts.progress.matrix.cells,
                    unsure: facts.progress.matrix.unsure.into_iter().map(cell).collect(),
                },
            },
        }
    };
    Ok(Accounts {
        science: account(SchoolAuthProfile::Science),
        tokyo_tech: account(SchoolAuthProfile::TokyoTech),
        otp_reset: cx.setup.otp_reset().map(|stage| wire_name(&stage)),
    })
}

impl Tool for AccountsStatus {
    const NAME: &'static str = "accounts_status";
    const DESCRIPTION: &'static str = "How the person's two school accounts stand: whether each is saved and signed in, what the last Connect ended with, and how far the person got in the app's account form (fields filled, OTP setup read, Matrix cells read and which to check). It never tells a username, password, code or letter. Read it once the person says they finished a step.";
    const EFFECT: Effect = Effect::Read;
    type Args = NoArgs;
    type Output = Accounts;

    fn run(cx: &Context<'_>, _: NoArgs) -> Result<Accounts, AgentError> {
        accounts(cx)
    }
}

pub(super) struct AccountsOpen;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct OpenArgs {
    step: SetupStep,
}

fn open(cx: &Context<'_>, step: SetupStep) -> Result<Accounts, AgentError> {
    cx.setup
        .open(step)
        .map_err(|error| CoreFailure::of(&error))?;
    accounts(cx)
}

impl Tool for AccountsOpen {
    const NAME: &'static str = "accounts_open";
    const DESCRIPTION: &'static str = "Bring the app forward at a step of its school account form, so the person can sign in there; otp-scan and matrix-scan turn the camera on. It returns at once with what accounts_status answers. The person types, scans and presses Connect themselves. Never ask for a password, a one-time code, an OTP secret, Matrix letters or a photo of either in the chat, and tell the person not to send them. Have the OTP setup (Science Tokyo) or the Matrix (Tokyo Tech) in the form before the first Connect: three failed ones block sign-ins for ten minutes.";
    const EFFECT: Effect = Effect::AccountSetup;
    const IDEMPOTENT: bool = true;
    type Args = OpenArgs;
    type Output = Accounts;

    fn run(cx: &Context<'_>, OpenArgs { step }: OpenArgs) -> Result<Accounts, AgentError> {
        // The schema leaves it out, but a client may send it all the same:
        // it has a tool of its own, marked destructive.
        if step == SetupStep::OtpReset {
            return Err(CoreFailure::new(
                ErrorCode::InvalidInput,
                "accounts_reset_otp replaces the school's OTP setup",
            )
            .into());
        }
        open(cx, step)
    }
}

pub(super) struct AccountsResetOtp;

impl Tool for AccountsResetOtp {
    const NAME: &'static str = "accounts_reset_otp";
    const DESCRIPTION: &'static str = "Replace the person's Science Tokyo one-time password setup at the school. The school codes in every authenticator they use now stop working for good. Only for a person who has no way to bring over the setup they have (accounts_open with otp-scan or otp-import keeps it working); say this and get their clear agreement first. The app opens the school's page, where the person signs in, then sets up and saves the new code; `otpReset` in accounts_status says how it goes. Never repeat it after `unknown`.";
    const EFFECT: Effect = Effect::AccountSetup;
    const DESTRUCTIVE: bool = true;
    const OPEN_WORLD: bool = true;
    type Args = NoArgs;
    type Output = Accounts;

    fn run(cx: &Context<'_>, _: NoArgs) -> Result<Accounts, AgentError> {
        open(cx, SetupStep::OtpReset)
    }
}
