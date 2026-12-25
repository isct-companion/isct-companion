//! Backup files: exporting the person's records, and putting a file back
//! whole or only what was edited in it.
use super::{coded, disagreed, invalid, single, Level, NoArguments, Operation, Person};
use crate::Core;
use app_local::{
    backup::{BackupError, BackupService},
    store::{RestoreChanges, RestoreEffect, RestoreItem, RestoreText, WorkspaceChangeSource},
};
use app_rules::{error::CoreFailure, workspace::backup::parse_import};
use futures_util::future::FutureExt;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Deserialize, JsonSchema)]
struct WholeFile {
    /// The backup file's whole path.
    file: PathBuf,
}

#[derive(Deserialize, JsonSchema)]
struct EditedFile {
    /// The whole path of the file as `backup export` wrote it.
    original: PathBuf,
    /// The whole path of the edited copy.
    file: PathBuf,
}

#[derive(Deserialize, JsonSchema)]
struct PreviewedFile {
    /// The whole path of the file as `backup export` wrote it, to preview
    /// `backup apply`; `backup import` is previewed when left out.
    original: Option<PathBuf>,
    /// The whole path of the file to put back.
    file: PathBuf,
}

pub(super) fn operations() -> Vec<Operation> {
    vec![
        single::<NoArguments, Value>(
            "backup",
            "export",
            "The person's own records as a backup file holds them",
            Level::Read,
            |core, _, _| async move { service(core).snapshot().map_err(coded) }.boxed(),
        ),
        single::<PreviewedFile, RestoreChanges>(
            "backup",
            "preview",
            "What putting a backup file back would change in what the app shows, without changing it",
            Level::Read,
            |core, _, PreviewedFile { original, file }| {
                async move {
                    let file = read(&file)?;
                    match original {
                        Some(original) => service(core).preview_edited(&read(&original)?, &file),
                        None => service(core).preview(&file, None),
                    }
                    .map_err(coded)
                }
                .boxed()
            },
        ),
        single::<EditedFile, ()>(
            "backup",
            "apply",
            "Makes only the changes an edited copy of an export has; when the app changed the same since, nothing is applied",
            Level::Confirmed,
            |core, person, EditedFile { original, file }| {
                async move {
                    let (before, after) = (read(&original)?, read(&file)?);
                    let backup = service(core);
                    let changes = backup.preview_edited(&before, &after);
                    agreed(person, "Apply the edits in", &file, changes)?;
                    backup
                        .apply_edited(&before, &after, WorkspaceChangeSource::CloudRestore)
                        .map_err(coded)
                }
                .boxed()
            },
        )
        .asking_itself(),
        single::<WholeFile, ()>(
            "backup",
            "import",
            "Puts the records of a backup file back as this device's newest edits, and deletes those it lacks; clouds that are on get them the next time the app syncs",
            Level::Confirmed,
            |core, person, WholeFile { file }| {
                async move {
                    let document = read(&file)?;
                    let backup = service(core);
                    let changes = backup.preview(&document, None);
                    agreed(person, "Go back to the records of", &file, changes)?;
                    backup
                        .restore(&document, WorkspaceChangeSource::CloudRestore)
                        .map_err(coded)
                }
                .boxed()
            },
        )
        .asking_itself(),
    ]
}

fn service(core: &Core) -> BackupService {
    BackupService::new(core.store.clone())
}

fn read(file: &Path) -> Result<Value, CoreFailure> {
    let document = std::fs::read_to_string(file)
        .map_err(|error| invalid(format!("{}: {error}", file.display())))?;
    parse_import(&document).map_err(coded)
}

/// Goes on only when the person agrees to what the file, as it was read,
/// changes.
fn agreed(
    person: &dyn Person,
    action: &str,
    file: &Path,
    changes: Result<RestoreChanges, BackupError>,
) -> Result<(), CoreFailure> {
    let changes = in_words(&changes.map_err(coded)?);
    let question = format!("{action} {}?\n{changes}", plain(&file.to_string_lossy()));
    if person.confirm(&question)? {
        Ok(())
    } else {
        Err(disagreed())
    }
}

fn in_words(changes: &RestoreChanges) -> String {
    if changes.sections.is_empty() {
        return "Nothing the app shows changes.".into();
    }
    let mut lines = Vec::new();
    for section in &changes.sections {
        let effect = match section.effect {
            RestoreEffect::Returned => "Added",
            RestoreEffect::Changed => "Changed",
            RestoreEffect::Removed => "Deleted",
        };
        lines.push(format!("{effect}:"));
        for item in &section.items {
            lines.push(format!("  {}", heading(item)));
            for field in &item.fields {
                let name = field
                    .name
                    .as_ref()
                    .map_or_else(String::new, |name| word(name) + ": ");
                lines.push(match (&field.before[..], &field.after[..]) {
                    ([], []) => format!("    {name}changed"),
                    (before, after) => format!("    {name}{} -> {}", words(before), words(after)),
                });
            }
        }
    }
    lines.join("\n")
}

fn heading(item: &RestoreItem) -> String {
    let detail = item
        .detail
        .as_ref()
        .map(|detail| format!(" ({})", word(detail)));
    format!(
        "{}: {}{}",
        word(&item.category),
        word(&item.name),
        detail.unwrap_or_default()
    )
}

fn words(texts: &[RestoreText]) -> String {
    match texts {
        [] => "none".into(),
        texts => texts.iter().map(word).collect::<Vec<_>>().join(", "),
    }
}

/// The command line speaks English, so a label is the last word of its key.
fn word(text: &RestoreText) -> String {
    match text {
        RestoreText::Text { text } => plain(text),
        RestoreText::Label { key } => key.rsplit('.').next().unwrap_or(key).into(),
        RestoreText::Date { date } => plain(date),
        RestoreText::Color { color } => plain(color),
    }
}

/// The file's text cannot move the cursor or start a line of its own, and so
/// pass for another question.
fn plain(text: &str) -> String {
    text.chars()
        .map(|letter| if letter.is_control() { ' ' } else { letter })
        .collect()
}
