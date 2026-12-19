//! The operations Core offers its entries, in one list: what each is called,
//! what it takes, how far it reaches and how it runs
//! (`approach/agent-tool-registry`). The command line and the MCP tools that
//! change something are made from this list; `tests/operations.rs` holds every
//! desktop command and phone SDK method against it.
//!
//! A query or change added to [`WorkspaceQuery`] or [`WorkspaceIntent`] is an
//! operation here by itself: its name, arguments and their descriptions come
//! from the type.
use crate::{
    backup::BackupService,
    course_query::FinderRequest,
    error_code::{Coded, CoreFailure, ErrorCode},
    notes::CourseFolder,
    operation_schema::input_schema,
    plan::ResetScope,
    schedule::WorkspaceQuery,
    school_auth::{
        import_otp, parse_matrix_text, OtpImportError, SchoolAuthProfile, SchoolCredentialStatus,
        SchoolCredentials, MATRIX_ROWS,
    },
    school_session::SchoolSessionSnapshot,
    workspace::WorkspaceIntent,
    Core,
};
use futures_util::future::{BoxFuture, FutureExt};
use schemars::JsonSchema;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{Map, Value};

/// How far an operation reaches (slotledger `j3cqr0`).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Level {
    /// Reads what is on this device.
    Read,
    /// Changes the person's own data on this device.
    Local,
    /// Signs in to the school, or reads from it what this device does not
    /// have yet.
    Network,
    /// Cannot be taken back: the person is told what it does and agrees each
    /// time (`Operation::call`). No argument answers for them.
    Confirmed,
}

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

/// The person at the entry that runs an operation. An entry without one
/// answers with a failure, never in their place.
pub trait Person: Send + Sync {
    fn ask(&self, question: Question) -> Result<String, CoreFailure>;
    /// Whether the person agrees to `action`, which says what will happen.
    fn confirm(&self, action: &str) -> Result<bool, CoreFailure>;
}

type Answer = Result<Value, CoreFailure>;
type Run = for<'a> fn(&'a Core, &'a dyn Person, Map<String, Value>) -> BoxFuture<'a, Answer>;

#[derive(Serialize)]
pub struct Operation {
    pub domain: &'static str,
    pub action: String,
    pub about: String,
    pub level: Level,
    /// The JSON Schema of each argument.
    pub arguments: Map<String, Value>,
    pub required: Vec<String>,
    /// The variant of the domain's type this operation is.
    #[serde(skip)]
    kind: Option<String>,
    #[serde(skip)]
    run: Run,
}

impl Operation {
    /// `domain.action`, the name every entry knows it by.
    pub fn name(&self) -> String {
        format!("{}.{}", self.domain, self.action)
    }

    /// Runs it with its arguments by name, once the person agreed where its
    /// level asks for that. One it does not take is refused, and a `now` left
    /// out is Core's own clock.
    pub async fn call(
        &self,
        core: &Core,
        person: &dyn Person,
        arguments: Map<String, Value>,
    ) -> Answer {
        let arguments = self.taken(arguments)?;
        if self.level == Level::Confirmed {
            let given = Value::Object(arguments.clone());
            if !person.confirm(&format!("{} {given}\n{}.", self.name(), self.about))? {
                return Err(CoreFailure::new(
                    ErrorCode::Cancelled,
                    "the person did not agree",
                ));
            }
        }
        (self.run)(core, person, arguments).await
    }

    /// The change a `commit` operation makes with these arguments, for an
    /// entry that commits it on its own terms (an agent's tools).
    #[cfg(feature = "agent")]
    pub(crate) fn intent(
        &self,
        arguments: Map<String, Value>,
    ) -> Result<WorkspaceIntent, CoreFailure> {
        intent(self.taken(arguments)?)
    }

    fn taken(&self, mut arguments: Map<String, Value>) -> Result<Map<String, Value>, CoreFailure> {
        if let Some(unknown) = arguments
            .keys()
            .find(|name| !self.arguments.contains_key(*name))
        {
            return Err(invalid(format!("{} takes no {unknown}", self.name())));
        }
        if self.arguments.contains_key("now") {
            arguments
                .entry("now")
                .or_insert_with(|| crate::clock::now().to_rfc3339().into());
        }
        if let Some(kind) = &self.kind {
            arguments.insert("kind".into(), kind.as_str().into());
        }
        Ok(arguments)
    }
}

/// Every operation, by domain.
pub fn operations() -> Vec<Operation> {
    let mut list = variants::<WorkspaceQuery>("query", Level::Read, |core, _, arguments| {
        async move {
            answer(
                &core
                    .schedule_query(vec![parse(arguments)?])
                    .map_err(coded)?,
            )
        }
        .boxed()
    });
    list.extend(variants::<WorkspaceIntent>(
        "commit",
        Level::Local,
        |core, _, arguments| {
            async move { answer(&core.workspace.commit(intent(arguments)?).map_err(coded)?) }
                .boxed()
        },
    ));
    list.push(single::<FinderRequest>(
        "courses",
        "search",
        "Search the year's course catalog",
        Level::Read,
        |core, _, arguments| {
            async move { answer(&core.finder_query(parse(arguments)?).map_err(coded)?) }.boxed()
        },
    ));
    list.push(single::<NoArguments>(
        "backup",
        "export",
        "The person's own records as a backup file holds them",
        Level::Read,
        |core, _, _| {
            async move {
                answer(
                    &BackupService::new(core.store.clone())
                        .snapshot()
                        .map_err(coded)?,
                )
            }
            .boxed()
        },
    ));
    list.push(single::<NoArguments>(
        "sync",
        "status",
        "When each kind of school data was last read and is next due",
        Level::Read,
        |core, _, _| async move { answer(&core.sync_snapshot().await) }.boxed(),
    ));
    list.push(single::<NoArguments>(
        "materials",
        "folder",
        "The folder course files and notes are kept in",
        Level::Read,
        |core, _, _| async move { answer(&core.course_files.info().map_err(coded)?) }.boxed(),
    ));
    list.push(single::<MaterialSource>(
        "materials",
        "open",
        "Where a course file is on this device, downloaded first when it is not there, or the files of an LMS folder or a ZIP",
        Level::Network,
        |core, _, arguments| {
            async move {
                let MaterialSource {
                    course_id,
                    source,
                    download,
                } = parse(arguments)?;
                let materials = core.course_files.materials().map_err(coded)?;
                answer(
                    &materials
                        .open(course_id, source, download, false, None)
                        .await
                        .map_err(coded)?,
                )
            }
            .boxed()
        },
    ));
    list.push(single::<NoteList>(
        "notes",
        "list",
        "A course's notes in the given sections",
        Level::Read,
        |core, _, arguments| {
            async move {
                let NoteList {
                    course_id,
                    sections,
                } = parse(arguments)?;
                let notes = core.course_files.notes().map_err(coded)?;
                answer(
                    &notes
                        .list(&core.store, &course_id, sections)
                        .map_err(coded)?,
                )
            }
            .boxed()
        },
    ));
    list.push(single::<NoteKey>(
        "notes",
        "read",
        "One note with its text",
        Level::Read,
        |core, _, arguments| {
            async move {
                let (folder, id) = parse::<NoteKey>(arguments)?.place();
                let notes = core.course_files.notes().map_err(coded)?;
                answer(&notes.read(&core.store, folder, id).map_err(coded)?)
            }
            .boxed()
        },
    ));
    list.push(single::<NoteText>(
        "notes",
        "save",
        "Writes a note, a new one when no id is given",
        Level::Local,
        |core, _, arguments| {
            async move {
                let NoteText {
                    course_id,
                    section,
                    id,
                    text,
                } = parse(arguments)?;
                let folder = CourseFolder { course_id, section };
                let notes = core.course_files.notes().map_err(coded)?;
                answer(&notes.save(&core.store, folder, id, text).map_err(coded)?)
            }
            .boxed()
        },
    ));
    list.push(single::<NoteMove>(
        "notes",
        "move",
        "Moves a note to the deleted notes, or back with `restore`",
        Level::Local,
        |core, _, arguments| {
            async move {
                let NoteMove {
                    course_id,
                    section,
                    id,
                    restore,
                } = parse(arguments)?;
                let folder = CourseFolder { course_id, section };
                let notes = core.course_files.notes().map_err(coded)?;
                answer(
                    &notes
                        .move_note(&core.store, folder, id, restore)
                        .map_err(coded)?,
                )
            }
            .boxed()
        },
    ));
    list.push(single::<NoArguments>(
        "accounts",
        "status",
        "The school accounts: which credentials are saved, and how each one's sign-in stands",
        Level::Read,
        |core, _, _| {
            async move {
                // The refusals kept on this device decide how an account stands.
                let auth = core.auth.clone();
                let credentials = tokio::task::spawn_blocking(move || {
                    auth.load_refusals()?;
                    auth.status()
                })
                .await
                .map_err(|error| CoreFailure::new(ErrorCode::Internal, error.to_string()))?
                .map_err(coded)?;
                answer(&SchoolAccounts {
                    credentials,
                    session: core.school_session(),
                })
            }
            .boxed()
        },
    ));
    list.push(single::<AccountLogin>(
        "accounts",
        "connect",
        "Signs in to a school account and saves it once the school accepts it; only the answer `connected` saved it. Asks for the password and the OTP setup or the Matrix, which are no arguments; one left blank stays as saved",
        Level::Network,
        |core, person, arguments| {
            async move {
                let AccountLogin { profile, username } = parse(arguments)?;
                let credentials = typed(person, profile, username)?;
                answer(
                    &core
                        .connect_school(profile, credentials)
                        .await
                        .map_err(coded)?,
                )
            }
            .boxed()
        },
    ));
    list.push(single::<Account>(
        "accounts",
        "delete",
        "Signs a school account out and deletes its saved credentials, from the person's other Apple devices too where iCloud Keychain keeps them",
        Level::Confirmed,
        |core, _, arguments| {
            async move {
                let Account { profile } = parse(arguments)?;
                answer(&core.delete_credentials(profile).await.map_err(coded)?)
            }
            .boxed()
        },
    ));
    list.extend(variants::<ResetScope>(
        "reset-preview",
        Level::Read,
        |core, _, arguments| {
            async move { answer(&core.reset_preview(parse(arguments)?).await.map_err(coded)?) }
                .boxed()
        },
    ));
    list
}

#[derive(JsonSchema)]
struct NoArguments {}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct MaterialSource {
    course_id: String,
    /// The address of an item, or of a folder's or a ZIP's file.
    source: String,
    /// Whether to download a file that is not on this device.
    #[serde(default = "yes")]
    download: bool,
}

const fn yes() -> bool {
    true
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
fn typed(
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
        SchoolAuthProfile::Science => (otp_setup(person)?, String::new()),
        SchoolAuthProfile::TokyoTech => (String::new(), matrix(person)?),
    };
    Ok(SchoolCredentials {
        username,
        password,
        otp_secret,
        matrix,
    })
}

fn otp_setup(person: &dyn Person) -> Result<String, CoreFailure> {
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
fn matrix(person: &dyn Person) -> Result<String, CoreFailure> {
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

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct NoteList {
    course_id: String,
    sections: Vec<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct NoteKey {
    course_id: String,
    section: String,
    id: String,
}

impl NoteKey {
    fn place(self) -> (CourseFolder, String) {
        let folder = CourseFolder {
            course_id: self.course_id,
            section: self.section,
        };
        (folder, self.id)
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct NoteText {
    course_id: String,
    section: String,
    #[serde(default)]
    id: String,
    text: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct NoteMove {
    course_id: String,
    section: String,
    id: String,
    #[serde(default)]
    restore: bool,
}

/// One operation per variant of a type tagged by `kind`.
fn variants<T: JsonSchema>(domain: &'static str, level: Level, run: Run) -> Vec<Operation> {
    let Some(Value::Array(variants)) = input_schema::<T>().remove("oneOf") else {
        return Vec::new();
    };
    variants
        .iter()
        .filter_map(|variant| {
            let mut operation = described(domain, level, variant, run);
            let kind = operation.arguments.remove("kind")?;
            let kind = kind.get("const")?.as_str()?.to_owned();
            operation.required.retain(|name| name != "kind");
            operation.action = kebab(&kind);
            operation.kind = Some(kind);
            Some(operation)
        })
        .collect()
}

fn single<T: JsonSchema>(
    domain: &'static str,
    action: &str,
    about: &str,
    level: Level,
    run: Run,
) -> Operation {
    Operation {
        action: action.into(),
        about: about.into(),
        ..described(domain, level, &Value::Object(input_schema::<T>()), run)
    }
}

fn described(domain: &'static str, level: Level, schema: &Value, run: Run) -> Operation {
    let names = |key: &str| {
        schema
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
    };
    Operation {
        domain,
        action: String::new(),
        about: schema
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .into(),
        level,
        arguments: schema
            .get("properties")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default(),
        required: names("required")
            .filter_map(Value::as_str)
            .filter(|name| *name != "now")
            .map(str::to_owned)
            .collect(),
        kind: None,
        run,
    }
}

/// `courseId` and `school-caches` alike as `course-id`, `school-caches`.
pub fn kebab(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    for letter in name.chars() {
        if letter.is_ascii_uppercase() {
            out.push('-');
        }
        out.push(match letter {
            '_' => '-',
            letter => letter.to_ascii_lowercase(),
        });
    }
    out
}

fn parse<T: DeserializeOwned>(arguments: Map<String, Value>) -> Result<T, CoreFailure> {
    serde_json::from_value(Value::Object(arguments)).map_err(|error| invalid(error.to_string()))
}

fn intent(arguments: Map<String, Value>) -> Result<WorkspaceIntent, CoreFailure> {
    let intent: WorkspaceIntent = parse(arguments)?;
    intent
        .check_draft()
        .map_err(|error| invalid(format!("draft: {error}")))?;
    Ok(intent)
}

fn answer(value: &impl Serialize) -> Answer {
    serde_json::to_value(value)
        .map_err(|error| CoreFailure::new(ErrorCode::Internal, error.to_string()))
}

fn coded(error: impl Coded) -> CoreFailure {
    CoreFailure::of(&error)
}

fn invalid(detail: String) -> CoreFailure {
    CoreFailure::new(ErrorCode::InvalidInput, detail)
}

#[cfg(test)]
#[path = "tests/operations.rs"]
mod tests;
