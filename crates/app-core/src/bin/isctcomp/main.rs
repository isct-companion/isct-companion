//! `isctcomp`: IsctCompanion on a command line (slotledger `vdzzx6`). Its
//! commands are Core's list of operations, `isctcomp <domain> <action>`, so
//! one added to Core is a command here without a line of its own. It parses
//! arguments, calls Core and prints; it decides nothing itself.
//!
//! Answers go to stdout as JSON, failures to stderr with Core's code. Only
//! `sync refresh` starts Core's background work, and only until it is done;
//! the network is used only by an operation that needs it (the school, or a
//! campus device for `campus-printer status`).
//! What such an operation asks the person goes over the terminal itself,
//! never stdin, stdout or stderr.
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

use app_core::{
    error::{CoreFailure, ErrorCode},
    files,
    operations::{kebab, operations, Operation, Person, Question},
    os_vault::{OsVault, APP_SERVICE},
    ports::{BoxFuture, SharedStore, WebCookie, VAULT_SERVICE},
    school::{SchoolAuthService, STATUS_FILE},
    store::DataStore,
    Core,
};
use clap::{Arg, ArgMatches, Command};
use serde::Serialize;
use serde_json::{Map, Value};
use std::{
    io::{IsTerminal, Write},
    path::PathBuf,
    process::ExitCode,
    sync::Arc,
};

/// Lists the operations, and their answers' types, instead of running one.
const OPERATIONS: &str = "operations";
const TYPES: &str = "types";

/// Whose school accounts a build signs in with (slotledger `rbczyk`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Login {
    /// The ones the installed app saved. On macOS they open only to a program
    /// with the app's signature and keychain group.
    App,
    /// Ones of its own, beside the app's and never mixed with them.
    Own,
}

/// Fixed when the program is built: `cli-app-login` is for the one that ships
/// inside the app.
const LOGIN: Login = if cfg!(feature = "cli-app-login") {
    Login::App
} else {
    Login::Own
};

/// The app's version, which `build.rs` gives every build.
const VERSION: &str = env!("ISCT_APP_VERSION");

impl Login {
    fn vault(self) -> OsVault {
        match self {
            #[cfg(target_os = "macos")]
            Self::App => OsVault::with_icloud_keychain(APP_SERVICE),
            #[cfg(not(target_os = "macos"))]
            Self::App => OsVault::local(APP_SERVICE),
            Self::Own => OsVault::local("isctcomp"),
        }
    }

    /// The folder that says what the vault holds. It goes with the vault, not
    /// with `--data`: the app's, or one only this program has.
    fn status_folder(self) -> String {
        match self {
            Self::App => VAULT_SERVICE.to_owned(),
            Self::Own => format!("{VAULT_SERVICE}.cli"),
        }
    }

    fn accounts(self) -> Result<SchoolAuthService, CoreFailure> {
        let folder = dirs::data_dir()
            .ok_or_else(|| invalid("this system names no data folder"))?
            .join(self.status_folder());
        Ok(SchoolAuthService::with_status_cache(
            self.vault(),
            folder.join(STATUS_FILE),
        ))
    }
}

/// The school websites the app's web view is signed in to, which only the app
/// reaches. Signing the app's account out here stays unfinished until the app
/// cleared them, and the app says so.
struct AppWebsites;

impl SharedStore for AppWebsites {
    fn write(&self, _: Vec<WebCookie>) -> BoxFuture<'_, Result<(), String>> {
        self.clear()
    }
    fn clear(&self) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async { Err("only the app reaches its web view".into()) })
    }
}

struct Terminal;

impl Person for Terminal {
    fn ask(&self, question: Question) -> Result<String, CoreFailure> {
        person_at_terminal()?;
        let prompt = format!("{question}: ");
        if question.hidden() {
            rpassword::prompt_password(prompt)
        } else {
            rprompt::prompt_reply(prompt)
        }
        .map_err(no_terminal)
    }

    fn confirm(&self, action: &str) -> Result<bool, CoreFailure> {
        person_at_terminal()?;
        rprompt::prompt_reply(format!("{action}\nType yes to go on: "))
            .map(|reply| reply.trim() == "yes")
            .map_err(no_terminal)
    }
}

/// Someone types at the terminal only when its input is ours. With input from
/// a pipe or nowhere, as a script or an agent runs it, nobody answers: the
/// prompt itself goes to the terminal, and on Windows a hidden console waits
/// for keys forever, so this answers at once instead.
fn person_at_terminal() -> Result<(), CoreFailure> {
    if std::io::stdin().is_terminal() {
        Ok(())
    } else {
        Err(no_terminal(std::io::Error::other(
            "its input is not a terminal",
        )))
    }
}

fn no_terminal(error: std::io::Error) -> CoreFailure {
    CoreFailure::new(
        ErrorCode::Unavailable,
        format!("this needs a terminal to ask at: {error}"),
    )
}

/// The desktop app's data folder: the development app's in a debug build, so
/// that one never upgrades the installed app's data. The installed app's
/// accounts go with its data.
fn app_folder(login: Login) -> Option<PathBuf> {
    let app = if cfg!(debug_assertions) && login == Login::Own {
        format!("{VAULT_SERVICE}.dev")
    } else {
        VAULT_SERVICE.to_owned()
    };
    dirs::data_dir().map(|folder| folder.join(app))
}

fn open(
    folder: Option<&PathBuf>,
    login: Login,
    accounts: SchoolAuthService,
) -> Result<Core, CoreFailure> {
    let folder = folder
        .cloned()
        .or_else(|| app_folder(login))
        .ok_or_else(|| invalid("this system names no data folder; pass --data"))?;
    // Core creates a missing folder; here that is a mistyped path.
    if !folder.is_dir() {
        return Err(invalid(format!("{} is not a folder", folder.display())));
    }
    let (store, _) = DataStore::initialize_dir(folder).map_err(|error| CoreFailure::of(&error))?;
    let core = Core::new(store, Arc::new(accounts));
    if login == Login::App {
        core.attach_web_cookies(Arc::new(AppWebsites));
    }
    let documents = dirs::document_dir()
        .ok_or_else(|| invalid("this system names no documents folder"))?
        .join(if cfg!(debug_assertions) && login == Login::Own {
            files::DEV_FOLDER
        } else {
            files::FOLDER
        });
    core.course_files
        .start(documents)
        .map_err(|error| CoreFailure::of(&error))?;
    Ok(core)
}

fn invalid(detail: impl Into<String>) -> CoreFailure {
    CoreFailure::new(ErrorCode::InvalidInput, detail)
}

fn json(value: &impl Serialize) -> Result<String, CoreFailure> {
    serde_json::to_string(value)
        .map_err(|error| CoreFailure::new(ErrorCode::Internal, error.to_string()))
}

/// The commands, made from Core's operations.
fn command(operations: &[Operation]) -> Command {
    let root = Command::new("isctcomp")
        .version(VERSION)
        .about("IsctCompanion on the command line. Answers are JSON.")
        .subcommand_required(true)
        .arg_required_else_help(true)
        .arg(
            Arg::new("data")
                .long("data")
                .global(true)
                .value_name("FOLDER")
                .value_parser(clap::value_parser!(PathBuf))
                .help("The data folder; the app's when left out. Quit the app first"),
        )
        .subcommand(Command::new(OPERATIONS).about("List every operation with its arguments"))
        .subcommand(Command::new(TYPES).about("Print the answers' TypeScript definitions"));
    let mut domains: Vec<Command> = Vec::new();
    for operation in operations {
        let action = action(operation);
        match domains
            .iter_mut()
            .find(|domain| domain.get_name() == operation.domain)
        {
            Some(domain) => *domain = std::mem::take(domain).subcommand(action),
            None => domains.push(
                Command::new(operation.domain)
                    .subcommand_required(true)
                    .arg_required_else_help(true)
                    .subcommand(action),
            ),
        }
    }
    root.subcommands(domains)
}

fn action(operation: &Operation) -> Command {
    let summary = operation.about.split(". ").next().unwrap_or_default();
    Command::new(operation.action.clone())
        .about(summary.replace('\n', " "))
        .long_about(operation.about.clone())
        .arg(
            Arg::new("json")
                .long("json")
                .value_name("OBJECT")
                .value_parser(|raw: &str| serde_json::from_str::<Map<String, Value>>(raw))
                .help("Arguments as one JSON object; a flag given as well wins"),
        )
        .args(operation.arguments.iter().map(|(name, schema)| {
            let about = schema
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .replace('\n', " ");
            let required = operation.required.contains(name);
            Arg::new(name.clone())
                .long(kebab(name))
                .value_name(if takes_text(schema) { "TEXT" } else { "JSON" })
                .help(match (required, about.is_empty()) {
                    (true, true) => "[required]".into(),
                    (true, false) => format!("{about} [required]"),
                    (false, _) => about,
                })
        }))
}

/// Whether a flag's words are the value itself; otherwise they are JSON.
fn takes_text(schema: &Value) -> bool {
    match schema.get("type") {
        Some(Value::String(kind)) => kind == "string",
        Some(Value::Array(kinds)) => kinds.iter().any(|kind| kind == "string"),
        // A choice among named values.
        _ => schema
            .get("oneOf")
            .and_then(Value::as_array)
            .is_some_and(|choices| {
                choices
                    .iter()
                    .all(|choice| choice.get("type").is_some_and(|kind| kind == "string"))
            }),
    }
}

fn arguments(
    operation: &Operation,
    matches: &ArgMatches,
) -> Result<Map<String, Value>, CoreFailure> {
    let mut given = matches
        .get_one::<Map<String, Value>>("json")
        .cloned()
        .unwrap_or_default();
    for (name, schema) in &operation.arguments {
        let Some(raw) = matches.get_one::<String>(name) else {
            continue;
        };
        let value = if takes_text(schema) {
            Value::String(raw.clone())
        } else {
            serde_json::from_str(raw)
                .map_err(|error| invalid(format!("--{}: {error}", kebab(name))))?
        };
        given.insert(name.clone(), value);
    }
    Ok(given)
}

async fn run(
    operations: &[Operation],
    matches: &ArgMatches,
    login: Login,
    accounts: SchoolAuthService,
    person: &dyn Person,
) -> Result<String, CoreFailure> {
    let (domain, matches) = matches
        .subcommand()
        .ok_or_else(|| invalid("no command given"))?;
    match domain {
        OPERATIONS => return json(&operations),
        TYPES => {
            return app_core::ts_export::typescript()
                .map_err(|error| CoreFailure::new(ErrorCode::Internal, error.to_string()))
        }
        _ => {}
    }
    let (action, matches) = matches
        .subcommand()
        .ok_or_else(|| invalid("no operation given"))?;
    let operation = operations
        .iter()
        .find(|operation| operation.domain == domain && operation.action == action)
        .ok_or_else(|| invalid(format!("no operation {domain}.{action}")))?;
    let arguments = arguments(operation, matches)?;
    let core = open(matches.get_one::<PathBuf>("data"), login, accounts)?;
    let answer = operation.call(&core, person, arguments).await;
    // Saves the school session an operation got, for the next run.
    core.shutdown().await;
    json(&answer?)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let operations = operations();
    let matches = command(&operations).get_matches();
    let answer = match LOGIN.accounts() {
        Ok(accounts) => run(&operations, &matches, LOGIN, accounts, &Terminal).await,
        Err(failure) => Err(failure),
    };
    let (written, code) = match answer {
        Ok(answer) => (writeln!(std::io::stdout(), "{answer}"), ExitCode::SUCCESS),
        Err(failure) => {
            let shown = json(&failure).unwrap_or_else(|_| failure.to_string());
            (writeln!(std::io::stderr(), "{shown}"), ExitCode::FAILURE)
        }
    };
    if written.is_err() {
        return ExitCode::FAILURE;
    }
    code
}

#[cfg(test)]
#[path = "../../tests/cli.rs"]
mod tests;
