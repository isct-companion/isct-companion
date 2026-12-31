//! The operations on the school accounts, and what they ask the person for.
use super::{coded, from_type::on_core, list::NoArguments, Level, Operation, Person};
use crate::Core;
use app_rules::error::{CoreFailure, ErrorCode};
use app_school::session::{
    auth::{
        import_otp, parse_matrix_text, OtpImportError, SchoolAuthProfile, SchoolCredentialStatus,
        SchoolCredentials, MATRIX_ROWS,
    },
    SchoolSessionSnapshot,
};
use futures_util::future::FutureExt;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What an operation asks the person for. A secret is only ever an answer to
/// one of these, never an argument: arguments end up in a shell's history and
/// in messages about what was wrong with them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Question {
    Username(SchoolAuthProfile),
    Password(SchoolAuthProfile),
    OtpSetup,
    /// One row of the Matrix card, from 1.
    MatrixRow(usize),
}

impl Question {
    /// Whether what is typed must not show.
    pub fn hidden(self) -> bool {
        !matches!(self, Self::Username(_))
    }
}

impl std::fmt::Display for Question {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // A person has two school accounts, so a question says whose it is.
        let account = |profile: &SchoolAuthProfile| match profile {
            SchoolAuthProfile::Science => "Science Tokyo account (LMS)",
            SchoolAuthProfile::TokyoTech => "Tokyo Tech account (教務Web)",
        };
        match self {
            Self::Username(profile) => {
                write!(f, "{}: username (blank: as saved)", account(profile))
            }
            Self::Password(profile) => {
                write!(f, "{}: password (blank: as saved)", account(profile))
            }
            Self::OtpSetup => write!(f, "OTP setup link or secret (blank: as saved, or none)"),
            Self::MatrixRow(1) => write!(f, "Matrix row 1, A to J (blank: as saved)"),
            Self::MatrixRow(row) => write!(f, "Matrix row {row}"),
        }
    }
}

pub(super) fn operations() -> Vec<Operation> {
    vec![
        on_core(
            "accounts",
            "status",
            "The school accounts: which credentials are saved, and how each one's sign-in stands",
            Level::Read,
            |core, _, NoArguments {}| status(core).boxed(),
        ),
        on_core(
            "accounts",
            "connect",
            "Signs in to a school account and saves it once the school accepts it; only the answer `connected` saved it. Asks for the password and the OTP setup or the Matrix, which are no arguments; one left blank stays as saved",
            Level::Network,
            |core, person, AccountLogin { profile, username }| {
                async move {
                    let credentials = ask_credentials(person, profile, username)?;
                    let connected = core.connect_school(profile, credentials).await;
                    connected.map_err(coded)
                }
                .boxed()
            },
        ),
        on_core(
            "accounts",
            "delete",
            "Signs a school account out and deletes its saved credentials, from the person's other Apple devices too where iCloud Keychain keeps them",
            Level::Confirmed,
            |core, _, Account { profile }| {
                async move { core.delete_credentials(profile).await.map_err(coded) }.boxed()
            },
        ),
    ]
}

async fn status(core: &Core) -> Result<SchoolAccounts, CoreFailure> {
    // The refusals kept on this device decide how an account stands.
    let auth = core.auth.clone();
    let credentials = tokio::task::spawn_blocking(move || {
        auth.load_refusals()?;
        auth.status()
    })
    .await
    .map_err(|error| CoreFailure::new(ErrorCode::Internal, error.to_string()))?
    .map_err(coded)?;
    Ok(SchoolAccounts {
        credentials,
        session: core.school_session(),
    })
}

#[derive(Serialize)]
struct SchoolAccounts {
    credentials: SchoolCredentialStatus,
    session: SchoolSessionSnapshot,
}

#[derive(Deserialize, JsonSchema)]
struct Account {
    profile: SchoolAuthProfile,
}

#[derive(Deserialize, JsonSchema)]
struct AccountLogin {
    /// The account: `science`, Science Tokyo's for the LMS, when left out, or
    /// `tokyo-tech`, Tokyo Tech's for 教務Web.
    #[serde(default = "science")]
    profile: SchoolAuthProfile,
    /// Asked for when left out.
    username: Option<String>,
}

const fn science() -> SchoolAuthProfile {
    SchoolAuthProfile::Science
}

/// What the person types for a sign-in. A wrong OTP setup or Matrix stops
/// here, before anything is sent.
pub(super) fn ask_credentials(
    person: &dyn Person,
    profile: SchoolAuthProfile,
    username: Option<String>,
) -> Result<SchoolCredentials, CoreFailure> {
    let username = match username {
        Some(username) => username,
        None => person.ask(Question::Username(profile))?,
    };
    let password = person.ask(Question::Password(profile))?;
    let (otp_secret, matrix) = match profile {
        SchoolAuthProfile::Science => (ask_otp_setup(person)?, String::new()),
        SchoolAuthProfile::TokyoTech => (String::new(), ask_matrix(person)?),
    };
    Ok(SchoolCredentials {
        username,
        password,
        otp_secret,
        matrix,
    })
}

fn ask_otp_setup(person: &dyn Person) -> Result<String, CoreFailure> {
    let text = person.ask(Question::OtpSetup)?;
    if text.trim().is_empty() {
        return Ok(String::new());
    }
    let mut accounts = import_otp(&text).map_err(coded)?;
    match (accounts.pop(), accounts.is_empty()) {
        (Some(account), true) => Ok(account.setup),
        // An export of several accounts; which is the school's is not asked.
        _ => Err(coded(OtpImportError::MultiplePages)),
    }
}

/// Reads the card row by row, as it is printed and as the app copies it. All
/// rows of a paste are read before a wrong one is refused: what is left would
/// go to the shell. An export on one line answers the first question whole.
fn ask_matrix(person: &dyn Person) -> Result<String, CoreFailure> {
    let mut text = person.ask(Question::MatrixRow(1))?;
    if text.trim().is_empty() {
        return Ok(String::new());
    }
    let mut row = 1;
    loop {
        match parse_matrix_text(&text) {
            Ok(matrix) => return Ok(matrix.cells),
            Err(error) if row == MATRIX_ROWS => return Err(coded(error)),
            Err(_) => {
                row += 1;
                text.push('\n');
                text.push_str(&person.ask(Question::MatrixRow(row))?);
            }
        }
    }
}
