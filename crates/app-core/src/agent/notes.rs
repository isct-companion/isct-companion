//! Tools for the person's course notes, the Markdown files beside a lesson's
//! material. Deleting a note stays with the person.
use super::registry::{Effect, Tool};
use super::{non_empty, AgentError, Context};
use crate::notes::{section_folder, CourseFolder, NoteError, Notes};
use crate::storage::StorageError;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

impl From<StorageError> for AgentError {
    fn from(error: StorageError) -> Self {
        match error {
            StorageError::Input(message) => Self::InvalidInput(message),
            StorageError::Storage(message) | StorageError::Denied(message) => {
                Self::Storage(message)
            }
        }
    }
}

impl From<NoteError> for AgentError {
    fn from(error: NoteError) -> Self {
        match error {
            NoteError::Input(message) => Self::InvalidInput(message),
            NoteError::TooLarge => Self::InvalidInput(error.to_string()),
            NoteError::Storage(message) => Self::Storage(message),
            NoteError::Lock => Self::Storage(error.to_string()),
        }
    }
}

fn folder(course_id: &str, section_id: u64) -> Result<CourseFolder, AgentError> {
    Ok(CourseFolder {
        course_id: non_empty(course_id, "courseId")?.to_owned(),
        section: section_folder(section_id),
    })
}

fn notes(cx: &Context<'_>) -> Result<Notes, AgentError> {
    Ok(cx.files.notes()?)
}

#[derive(Serialize, JsonSchema)]
pub(super) struct Note {
    id: String,
    /// Its first line.
    name: String,
    bytes: u64,
}

pub(super) struct NotesList;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct ListArgs {
    /// A course's `id` in `courses`.
    course_id: String,
    /// A lesson's `sectionId` in `course_content`, or its `section` when it
    /// has no id.
    section_id: u64,
}

#[derive(Serialize, JsonSchema)]
pub(super) struct ListAnswer {
    notes: Vec<Note>,
}

impl Tool for NotesList {
    const NAME: &'static str = "notes_list";
    const DESCRIPTION: &'static str = "The person's notes of one lesson of a course.";
    const EFFECT: Effect = Effect::Read;
    type Args = ListArgs;
    type Output = ListAnswer;

    fn run(cx: &Context<'_>, args: ListArgs) -> Result<ListAnswer, AgentError> {
        let folder = folder(&args.course_id, args.section_id)?;
        Ok(ListAnswer {
            notes: notes(cx)?
                .list(cx.store, &folder.course_id, vec![folder.section])?
                .into_iter()
                .map(|note| Note {
                    id: note.id,
                    name: note.name,
                    bytes: note.bytes,
                })
                .collect(),
        })
    }
}

pub(super) struct NotesRead;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct ReadArgs {
    course_id: String,
    section_id: u64,
    /// A note's `id` in `notes_list`.
    id: String,
}

#[derive(Serialize, JsonSchema)]
pub(super) struct ReadAnswer {
    id: String,
    /// Markdown.
    text: String,
}

impl Tool for NotesRead {
    const NAME: &'static str = "notes_read";
    const DESCRIPTION: &'static str = "One of the person's course notes with its text.";
    const EFFECT: Effect = Effect::Read;
    type Args = ReadArgs;
    type Output = ReadAnswer;

    fn run(cx: &Context<'_>, args: ReadArgs) -> Result<ReadAnswer, AgentError> {
        let folder = folder(&args.course_id, args.section_id)?;
        let note = notes(cx)?.read(cx.store, folder, args.id)?;
        Ok(ReadAnswer {
            id: note.id,
            text: note.text.unwrap_or_default(),
        })
    }
}

pub(super) struct NotesSave;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct SaveArgs {
    course_id: String,
    /// A lesson's `sectionId` in `course_content`, or its `section` when it
    /// has no id.
    section_id: u64,
    /// The note to replace, as `notes_list` gives it; left out for a new one.
    #[serde(default)]
    id: Option<String>,
    /// The whole note, Markdown; at most 1 MB.
    text: String,
}

#[derive(Serialize, JsonSchema)]
pub(super) struct Saved {
    id: String,
}

impl Tool for NotesSave {
    const NAME: &'static str = "notes_save";
    const DESCRIPTION: &'static str = "Write a course note. With an `id` it replaces the note's whole text, so read it first; without one it makes a new note.";
    const EFFECT: Effect = Effect::LocalWrite;
    const DESTRUCTIVE: bool = true;
    type Args = SaveArgs;
    type Output = Saved;

    fn run(cx: &Context<'_>, args: SaveArgs) -> Result<Saved, AgentError> {
        let folder = folder(&args.course_id, args.section_id)?;
        let notes = notes(cx)?;
        let id = args.id.unwrap_or_default();
        if !id.is_empty() {
            // An id the agent made up would become a note nobody asked for.
            notes.read(cx.store, folder.clone(), id.clone())?;
        }
        let note = notes.save(cx.store, folder, id, args.text)?;
        Ok(Saved { id: note.id })
    }
}
