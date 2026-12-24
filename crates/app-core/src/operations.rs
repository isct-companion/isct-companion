//! The operations Core offers its entries, in one list: what each is called,
//! what it takes, how far it reaches and how it runs
//! (`approach/agent-tool-registry`). The command line is made from this list,
//! and so are the MCP tools for changes, notes and course files;
//! `tests/operations.rs` holds every desktop command and phone SDK method
//! against it. What an operation does is `Core`'s; this is only the list.
//!
//! A query or change added to [`WorkspaceQuery`] or [`WorkspaceIntent`] is an
//! operation here by itself: its name, arguments and their descriptions come
//! from the type.
pub(crate) mod schema;

use schema::input_schema;

use crate::{
    assignments::workspaces::{CreatedWorkspace, HandInView},
    course_files::CourseFiles,
    read_models::schedule::ScheduleQuerySnapshot,
    reset::{ResetReport, ResetScope},
    workspace::{WorkspaceCommit, WorkspaceIntent},
    Core,
};
use app_jobs::{
    school::{Hint, Scope},
    status::SyncSnapshot,
};
use app_local::{
    backup::BackupService,
    files::{
        notes::{section_folder, CourseFolder},
        workspaces::WorkspaceInfo,
    },
    store::WorkspaceChangeSource,
};
use app_rules::{
    error::{Coded, CoreFailure, ErrorCode},
    finder::{FinderPage, FinderRequest},
    school::site::SchoolSite,
    views::query::WorkspaceQuery,
    workspace::backup::parse_import,
};
#[cfg(feature = "campus-printer")]
use app_school::printer::CampusPrinterStatus;
use app_school::session::{
    auth::{
        import_otp, parse_matrix_text, OtpImportError, SchoolAuthProfile, SchoolCredentialStatus,
        SchoolCredentials, MATRIX_ROWS,
    },
    SchoolConnectOutcome, SchoolSessionSnapshot,
};
use futures_util::future::{BoxFuture, FutureExt};
use schemars::JsonSchema;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{future::Future, path::PathBuf, time::Duration};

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
/// What an operation does, in its own types: `T` it takes, `R` it answers.
type Run<T, R> = for<'a> fn(&'a Core, &'a dyn Person, T) -> BoxFuture<'a, Result<R, CoreFailure>>;
type RunOnCore = Box<
    dyn for<'a> Fn(&'a Core, &'a dyn Person, Map<String, Value>) -> BoxFuture<'a, Answer>
        + Send
        + Sync,
>;
type RunInFolder =
    Box<dyn Fn(CourseFiles, Map<String, Value>) -> BoxFuture<'static, Answer> + Send + Sync>;

enum Runs {
    OnCore(RunOnCore),
    /// Needs the person's course folder and nothing else of Core, so the
    /// agent's tools run it as it is.
    InFolder(RunInFolder),
}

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
    run: Runs,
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
                return Err(disagreed());
            }
        }
        match &self.run {
            Runs::OnCore(run) => run(core, person, arguments).await,
            Runs::InFolder(run) => run(core.course_files.clone(), arguments).await,
        }
    }

    /// Runs an operation on the course folder for an entry that holds no
    /// whole Core (an agent's tools).
    #[cfg(feature = "agent")]
    pub(crate) async fn call_in_folder(
        &self,
        files: &CourseFiles,
        arguments: Map<String, Value>,
    ) -> Answer {
        match &self.run {
            Runs::InFolder(run) => run(files.clone(), self.taken(arguments)?).await,
            Runs::OnCore(_) => Err(CoreFailure::new(
                ErrorCode::Internal,
                format!("{} needs all of Core", self.name()),
            )),
        }
    }

    /// The change a `commit` operation makes with these arguments, for an
    /// entry that commits it on its own terms (an agent's tools).
    #[cfg(feature = "agent")]
    pub(crate) fn intent(
        &self,
        arguments: Map<String, Value>,
    ) -> Result<WorkspaceIntent, CoreFailure> {
        drafted(parse(self.taken(arguments)?)?)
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
                .or_insert_with(|| app_infra::clock::now().to_rfc3339().into());
        }
        if let Some(kind) = &self.kind {
            arguments.insert("kind".into(), kind.as_str().into());
        }
        Ok(arguments)
    }
}

/// Every operation, by domain.
pub fn operations() -> Vec<Operation> {
    let mut list = variants::<WorkspaceQuery, ScheduleQuerySnapshot>(
        "query",
        Level::Read,
        |core, _, query| async move { core.schedule_query(vec![query]).map_err(coded) }.boxed(),
    );
    list.extend(variants::<WorkspaceIntent, WorkspaceCommit>(
        "commit",
        Level::Local,
        |core, person, intent| {
            async move {
                let intent = drafted(intent)?;
                // A program at a shell must not let itself in.
                if changes_agent_access(&intent)
                    && !person.confirm("This changes what AI agents may do in the app.")?
                {
                    return Err(disagreed());
                }
                core.workspace.commit(intent).map_err(coded)
            }
            .boxed()
        },
    ));
    list.push(single::<FinderRequest, FinderPage>(
        "courses",
        "search",
        "Search the year's course catalog",
        Level::Read,
        |core, _, request| async move { core.finder_query(request).map_err(coded) }.boxed(),
    ));
    list.push(single::<NoArguments, Value>(
        "backup",
        "export",
        "The person's own records as a backup file holds them",
        Level::Read,
        |core, _, _| {
            async move {
                BackupService::new(core.store.clone())
                    .snapshot()
                    .map_err(coded)
            }
            .boxed()
        },
    ));
    list.push(single::<BackupFile, ()>(
        "backup",
        "import",
        "Puts the records of a backup file back as this device's newest edits; clouds that are on get them the next time the app syncs",
        Level::Confirmed,
        |core, _, BackupFile { file }| {
            async move {
                let document = std::fs::read_to_string(&file)
                    .map_err(|error| invalid(format!("{}: {error}", file.display())))?;
                BackupService::new(core.store.clone())
                    .restore(
                        &parse_import(&document).map_err(coded)?,
                        WorkspaceChangeSource::CloudRestore,
                    )
                    .map_err(coded)
            }
            .boxed()
        },
    ));
    list.push(single::<CachesReset, ResetReport>(
        "reset",
        "school-caches",
        "Clears what was read from the school, to read it again; the person's own records, saved accounts and the school pages' sign-in stay",
        Level::Confirmed,
        |core, _, CachesReset { delete_downloads }| {
            async move {
                core.reset(ResetScope::SchoolCaches {
                    // Those cookies are in the app's web view.
                    sign_out_web: false,
                    delete_downloads,
                })
                .await
                .map_err(coded)
            }
            .boxed()
        },
    ));
    list.push(single::<NoArguments, SyncSnapshot>(
        "sync",
        "status",
        "When each kind of school data was last read and is next due",
        Level::Read,
        |core, _, _| async move { Ok(core.sync_snapshot().await) }.boxed(),
    ));
    list.push(single::<RefreshWanted, Refreshed>(
        "sync",
        "refresh",
        "Reads the school's data again now, with whatever else is due, and waits at most five minutes until nothing is left to do. That is no success by itself: `sync` says how each source stands, an account not connected or a read that failed among them",
        Level::Network,
        |core, _, RefreshWanted { source }| {
            async move {
                core.sync_hint(Hint::Refresh {
                    scope: source.scope(),
                });
                let finished = core.sync.wait_quiet(REFRESH_LIMIT).await;
                Ok(Refreshed {
                    finished,
                    sync: core.sync_snapshot().await,
                })
            }
            .boxed()
        },
    ));
    list.push(in_folder(
        "materials",
        "folder",
        "The folder course files and notes are kept in",
        Level::Read,
        |files, NoArguments {}| async move { files.info().map_err(coded) },
    ));
    list.push(in_folder(
        "materials",
        "choose-folder",
        "Keeps course files, notes and assignment workspaces in another folder from now on, or in the app's own again without one; what the folder before holds stays there",
        Level::Local,
        |files, chosen: ChosenFolder| async move {
            // The app's own picker only offers folders that exist.
            if let Some(folder) = chosen.folder.as_deref().filter(|folder| !folder.is_dir()) {
                return Err(invalid(format!("{} is not a folder", folder.display())));
            }
            files.choose(chosen.folder.as_deref()).map_err(coded)
        },
    ));
    list.push(in_folder(
        "materials",
        "open",
        "Where a course file is on this device, downloaded first when it is not there, or the files of an LMS folder or a ZIP",
        Level::Network,
        |files, wanted: MaterialSource| async move {
            let materials = files.materials().map_err(coded)?;
            let limit = (!wanted.large).then(|| materials.automatic_download_limit());
            materials
                .open(wanted.course_id, wanted.source, wanted.download, true, limit)
                .await
                .map_err(coded)
        },
    ));
    list.push(in_folder(
        "notes",
        "list",
        "The person's notes of some lessons of a course",
        Level::Read,
        |files, wanted: NoteList| async move {
            let sections = wanted.section_ids.into_iter().map(section_folder).collect();
            let notes = files.notes().map_err(coded)?;
            notes
                .list(files.store(), &wanted.course_id, sections)
                .map_err(coded)
        },
    ));
    list.push(in_folder(
        "notes",
        "read",
        "One note with its text",
        Level::Read,
        |files, note: NoteKey| async move {
            let folder = lesson(note.course_id, note.section_id);
            let notes = files.notes().map_err(coded)?;
            notes.read(files.store(), folder, note.id).map_err(coded)
        },
    ));
    list.push(in_folder(
        "notes",
        "save",
        "Writes a note: the whole text of the one `id` names, or a new one without it",
        Level::Local,
        |files, note: NoteText| async move {
            let folder = lesson(note.course_id, note.section_id);
            let notes = files.notes().map_err(coded)?;
            if let Some(id) = &note.id {
                // A made-up id would become a note nobody asked for.
                notes
                    .read(files.store(), folder.clone(), id.clone())
                    .map_err(coded)?;
            }
            notes
                .save(
                    files.store(),
                    folder,
                    note.id.unwrap_or_default(),
                    note.text,
                )
                .map_err(coded)
        },
    ));
    list.push(in_folder(
        "notes",
        "move",
        "Moves a note to the deleted notes, or back with `restore`",
        Level::Local,
        |files, note: NoteMove| async move {
            let folder = lesson(note.course_id, note.section_id);
            let notes = files.notes().map_err(coded)?;
            notes
                .move_note(files.store(), folder, note.id, note.restore)
                .map_err(coded)
        },
    ));
    list.push(single::<AssignmentKey, HandInView>(
        "workspaces",
        "show",
        "An assignment's workspace folder, when it has one, and how the assignment can be handed in",
        Level::Read,
        |core, _, AssignmentKey { assignment }| {
            async move { core.assignment_workspaces.hand_in(&assignment).map_err(coded) }.boxed()
        },
    ));
    list.push(single::<AssignmentKey, CreatedWorkspace>(
        "workspaces",
        "create",
        "Makes an assignment's workspace folder with its attachments, `ASSIGNMENT.md` and an empty `submit` folder, or answers the one it has; an attachment that could not be downloaded is listed as missing",
        Level::Network,
        |core, _, AssignmentKey { assignment }| {
            async move {
                core.assignment_workspaces
                    .create(&assignment)
                    .await
                    .map_err(coded)
            }
            .boxed()
        },
    ));
    list.push(single::<SubmissionForm, WorkspaceInfo>(
        "workspaces",
        "set-submission",
        "Whether a workspace's `submit` folder is handed in as one ZIP, and the ZIP's name",
        Level::Local,
        |core, _, form| {
            async move {
                core.assignment_workspaces
                    .at()
                    .and_then(|all| all.set_submission(&form.path, form.zip, &form.zip_name))
                    .map_err(coded)
            }
            .boxed()
        },
    ));
    list.push(single::<WorkspacePath, ()>(
        "workspaces",
        "delete",
        "Deletes a workspace folder with everything in it, the person's own files too",
        Level::Confirmed,
        |core, _, WorkspacePath { path }| {
            async move {
                core.assignment_workspaces
                    .at()
                    .and_then(|all| all.delete(&path))
                    .map_err(coded)
            }
            .boxed()
        },
    ));
    list.push(single::<NoArguments, usize>(
        "workspaces",
        "clean",
        "Deletes every workspace folder nothing changed in for a month, and answers how many",
        Level::Confirmed,
        |core, _, _| {
            async move {
                core.assignment_workspaces
                    .at()
                    .and_then(|all| all.clean())
                    .map_err(coded)
            }
            .boxed()
        },
    ));
    list.push(single::<NoArguments, SchoolAccounts>(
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
                Ok(SchoolAccounts {
                    credentials,
                    session: core.school_session(),
                })
            }
            .boxed()
        },
    ));
    list.push(single::<AccountLogin, SchoolConnectOutcome>(
        "accounts",
        "connect",
        "Signs in to a school account and saves it once the school accepts it; only the answer `connected` saved it. Asks for the password and the OTP setup or the Matrix, which are no arguments; one left blank stays as saved",
        Level::Network,
        |core, person, AccountLogin { profile, username }| {
            async move {
                let credentials = typed(person, profile, username)?;
                core.connect_school(profile, credentials)
                    .await
                    .map_err(coded)
            }
            .boxed()
        },
    ));
    list.push(single::<Account, SchoolSessionSnapshot>(
        "accounts",
        "retry",
        "Signs in to a school account once more with the credentials saved now, after one that failed or was refused; the answer says how the account then stands",
        Level::Network,
        |core, _, Account { profile }| {
            async move { Ok(core.retry_school(profile).await) }.boxed()
        },
    ));
    list.push(single::<Account, bool>(
        "accounts",
        "delete",
        "Signs a school account out and deletes its saved credentials, from the person's other Apple devices too where iCloud Keychain keeps them",
        Level::Confirmed,
        |core, _, Account { profile }| {
            async move { core.delete_credentials(profile).await.map_err(coded) }.boxed()
        },
    ));
    #[cfg(feature = "campus-printer")]
    list.push(single::<NoArguments, CampusPrinterStatus>(
        "campus-printer",
        "status",
        "Whose student ID campus print jobs bill, whether the printer answers on this network, and whether the system has the app's printer queue",
        Level::Read,
        |core, _, _| async move { Ok(core.campus_printer_status().await) }.boxed(),
    ));
    list.extend(variants::<ResetScope, ResetReport>(
        "reset-preview",
        Level::Read,
        |core, _, scope| async move { core.reset_preview(scope).await.map_err(coded) }.boxed(),
    ));
    list
}

#[derive(Deserialize, JsonSchema)]
struct NoArguments {}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct MaterialSource {
    /// The course whose folder keeps the file.
    course_id: String,
    /// The address of an item, or of a folder's or a ZIP's file.
    source: String,
    /// Whether to download a file that is not on this device.
    #[serde(default = "yes")]
    download: bool,
    /// Whether to download it even over the size limit the person set for
    /// automatic downloads (20 MB unless they changed it).
    #[serde(default = "yes")]
    large: bool,
}

const fn yes() -> bool {
    true
}

/// How long a refresh waits. What is still being read then stops with the
/// command line, and the next one takes it up.
const REFRESH_LIMIT: Duration = Duration::from_secs(300);

#[derive(Deserialize, JsonSchema)]
struct RefreshWanted {
    /// What to read again; everything when left out.
    #[serde(default)]
    source: RefreshSource,
}

#[derive(Default, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
enum RefreshSource {
    #[default]
    Everything,
    /// Courses, material and assignments.
    Lms,
    /// 教務Web: registrations, grades and credits.
    Kyomu,
    /// The calendar, exams and guides Isct-Data publishes; needs no account.
    References,
}

impl RefreshSource {
    fn scope(self) -> Scope {
        let site = |site| Scope::Site { site };
        match self {
            Self::Everything => Scope::Everything,
            Self::Lms => site(SchoolSite::ScienceLms),
            Self::Kyomu => site(SchoolSite::Kyomu),
            Self::References => Scope::References,
        }
    }
}

#[derive(Serialize)]
struct Refreshed {
    /// Whether nothing was left to do before the wait ended. A source that
    /// cannot be read now leaves nothing to do either.
    finished: bool,
    sync: SyncSnapshot,
}

#[derive(Deserialize, JsonSchema)]
struct BackupFile {
    /// The backup file's whole path.
    file: PathBuf,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct CachesReset {
    /// Also removes the course files that were downloaded.
    #[serde(default)]
    delete_downloads: bool,
}

#[derive(Deserialize, JsonSchema)]
struct ChosenFolder {
    /// The folder's whole path; the app's own folder when left out.
    folder: Option<PathBuf>,
}

#[derive(Deserialize, JsonSchema)]
struct AssignmentKey {
    /// The assignment's `id`.
    assignment: String,
}

#[derive(Deserialize, JsonSchema)]
struct WorkspacePath {
    /// The workspace's `path`, as `workspaces show` answers it.
    path: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct SubmissionForm {
    /// The workspace's `path`, as `workspaces show` answers it.
    path: String,
    zip: bool,
    /// The folder's own name when left out.
    #[serde(default)]
    zip_name: String,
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
    /// Lessons by the id of their LMS section, or its number when it has none.
    section_ids: Vec<u64>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct NoteKey {
    course_id: String,
    section_id: u64,
    id: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct NoteText {
    course_id: String,
    section_id: u64,
    id: Option<String>,
    /// Markdown, at most 1 MB.
    text: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct NoteMove {
    course_id: String,
    section_id: u64,
    id: String,
    #[serde(default)]
    restore: bool,
}

fn lesson(course_id: String, section_id: u64) -> CourseFolder {
    CourseFolder {
        course_id,
        section: section_folder(section_id),
    }
}

/// One operation per variant of a type tagged by `kind`.
fn variants<T, R>(domain: &'static str, level: Level, run: Run<T, R>) -> Vec<Operation>
where
    T: DeserializeOwned + JsonSchema + 'static,
    R: Serialize + 'static,
{
    let Some(Value::Array(variants)) = input_schema::<T>().remove("oneOf") else {
        return Vec::new();
    };
    variants
        .iter()
        .filter_map(|variant| {
            let mut operation = described(domain, level, variant, on_core(run));
            let kind = operation.arguments.remove("kind")?;
            let kind = kind.get("const")?.as_str()?.to_owned();
            operation.required.retain(|name| name != "kind");
            operation.action = kebab(&kind);
            operation.kind = Some(kind);
            Some(operation)
        })
        .collect()
}

/// One operation, declared whole: its name, what it says it does, how far it
/// reaches, the type it takes and the type it answers.
fn single<T, R>(
    domain: &'static str,
    action: &str,
    about: &str,
    level: Level,
    run: Run<T, R>,
) -> Operation
where
    T: DeserializeOwned + JsonSchema + 'static,
    R: Serialize + 'static,
{
    Operation {
        action: action.into(),
        about: about.into(),
        ..described(
            domain,
            level,
            &Value::Object(input_schema::<T>()),
            on_core(run),
        )
    }
}

/// The one place an operation's types meet the JSON its entries speak.
fn on_core<T, R>(run: Run<T, R>) -> Runs
where
    T: DeserializeOwned + 'static,
    R: Serialize + 'static,
{
    Runs::OnCore(Box::new(move |core, person, arguments| {
        let work = parse(arguments).map(|arguments| run(core, person, arguments));
        async move { answer(&work?.await?) }.boxed()
    }))
}

/// An operation that needs the course folder alone.
fn in_folder<T, R, F>(
    domain: &'static str,
    action: &str,
    about: &str,
    level: Level,
    run: fn(CourseFiles, T) -> F,
) -> Operation
where
    T: DeserializeOwned + JsonSchema + Send + 'static,
    R: Serialize,
    F: Future<Output = Result<R, CoreFailure>> + Send + 'static,
{
    let run: RunInFolder = Box::new(move |files, arguments| {
        let work = parse(arguments).map(|arguments| run(files, arguments));
        async move { answer(&work?.await?) }.boxed()
    });
    Operation {
        action: action.into(),
        about: about.into(),
        ..described(
            domain,
            level,
            &Value::Object(input_schema::<T>()),
            Runs::InFolder(run),
        )
    }
}

fn described(domain: &'static str, level: Level, schema: &Value, run: Runs) -> Operation {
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

/// `intent`, unless the draft it carries is one no form would send.
fn drafted(intent: WorkspaceIntent) -> Result<WorkspaceIntent, CoreFailure> {
    intent
        .check_draft()
        .map_err(|error| invalid(format!("draft: {error}")))?;
    Ok(intent)
}

/// Whether `intent` sets the switches of Settings → AI agents.
fn changes_agent_access(intent: &WorkspaceIntent) -> bool {
    let WorkspaceIntent::UpdateSettings { shown, edited } = intent else {
        return false;
    };
    let access = |settings: &Value| settings.get("agentAccess").cloned();
    access(edited) != shown.as_ref().and_then(access)
}

fn disagreed() -> CoreFailure {
    CoreFailure::new(ErrorCode::Cancelled, "the person did not agree")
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
