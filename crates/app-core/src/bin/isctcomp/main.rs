//! `isctcomp`: IsctCompanion on a command line (slotledger `vdzzx6`). Its
//! commands are Core's list of operations, `isctcomp <domain> <action>`, so
//! one added to Core is a command here without a line of its own. It parses
//! arguments, calls Core and prints; it decides nothing itself.
//!
//! Answers go to stdout as JSON, failures to stderr with Core's code. It
//! starts no background work, reads no school data from the network (an
//! operation such as `campus-printer status` may try a campus device), and the
//! school accounts are out of its reach.
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

use app_core::{
    course_files,
    data::DataStore,
    error_code::{CoreFailure, ErrorCode},
    operations::{kebab, operations, Operation},
    ports::{SecretError, SecretVault, VAULT_SERVICE},
    school_auth::SchoolAuthService,
    Core,
};
use clap::{Arg, ArgMatches, Command};
use serde::Serialize;
use serde_json::{Map, Value};
use std::{io::Write, path::PathBuf, process::ExitCode, sync::Arc};

/// Lists the operations, and their answers' types, instead of running one.
const OPERATIONS: &str = "operations";
const TYPES: &str = "types";

/// The command line has no keychain access yet: it finds no account and
/// saves none.
struct NoAccounts;

impl SecretVault for NoAccounts {
    fn store(&self, _: &str, _: &str) -> Result<(), SecretError> {
        Err(SecretError::Access("isctcomp keeps no accounts".into()))
    }
    fn load(&self, _: &str) -> Result<Option<String>, SecretError> {
        Ok(None)
    }
    fn delete(&self, _: &str) -> Result<(), SecretError> {
        Err(SecretError::Access("isctcomp keeps no accounts".into()))
    }
}

/// The desktop app's data folder: the development app's in a debug build, so
/// that one never upgrades the installed app's data.
fn app_folder() -> Option<PathBuf> {
    let app = if cfg!(debug_assertions) {
        format!("{VAULT_SERVICE}.dev")
    } else {
        VAULT_SERVICE.to_owned()
    };
    dirs::data_dir().map(|folder| folder.join(app))
}

fn open(folder: Option<&PathBuf>) -> Result<Core, CoreFailure> {
    let folder = folder
        .cloned()
        .or_else(app_folder)
        .ok_or_else(|| invalid("this system names no data folder; pass --data"))?;
    // Core creates a missing folder; here that is a mistyped path.
    if !folder.is_dir() {
        return Err(invalid(format!("{} is not a folder", folder.display())));
    }
    let (store, _) = DataStore::initialize_dir(folder).map_err(|error| CoreFailure::of(&error))?;
    let core = Core::new(store, Arc::new(SchoolAuthService::new(NoAccounts)));
    let documents = dirs::document_dir()
        .ok_or_else(|| invalid("this system names no documents folder"))?
        .join(if cfg!(debug_assertions) {
            course_files::DEV_FOLDER
        } else {
            course_files::FOLDER
        });
    core.course_files
        .start(documents)
        .map_err(|error| CoreFailure::of(&error))?;
    // The same app's printer queue as its data folder.
    #[cfg(windows)]
    app_core::campus_printer::use_windows_queue(if cfg!(debug_assertions) {
        app_core::campus_printer::DEV_WINDOWS_QUEUE
    } else {
        app_core::campus_printer::WINDOWS_QUEUE
    });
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
        .version(env!("CARGO_PKG_VERSION"))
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

async fn run(operations: &[Operation], matches: &ArgMatches) -> Result<String, CoreFailure> {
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
    let core = open(matches.get_one::<PathBuf>("data"))?;
    json(&operation.call(&core, arguments).await?)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let operations = operations();
    let matches = command(&operations).get_matches();
    let (written, code) = match run(&operations, &matches).await {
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
