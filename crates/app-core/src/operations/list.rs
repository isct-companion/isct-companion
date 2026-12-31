//! Every operation, by domain, with the arguments it takes.
use super::{
    accounts, coded,
    from_type::{in_folder, on_core, variants},
    Level, Operation,
};
use crate::{reset::ResetScope, workspace::WorkspaceIntent};
use app_local::{
    backup::BackupService,
    files::notes::{section_folder, CourseFolder},
};
use app_rules::{finder::FinderRequest, views::query::WorkspaceQuery};
use futures_util::future::FutureExt;
use schemars::JsonSchema;
use serde::Deserialize;

pub fn operations() -> Vec<Operation> {
    [
        queries(),
        changes(),
        course_catalog(),
        own_records(),
        materials(),
        notes(),
        accounts::operations(),
        #[cfg(feature = "campus-printer")]
        campus_printer(),
        reset_previews(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn queries() -> Vec<Operation> {
    variants("query", Level::Read, |core, _, query: WorkspaceQuery| {
        async move { core.schedule_query(vec![query]).map_err(coded) }.boxed()
    })
}

fn changes() -> Vec<Operation> {
    variants("commit", Level::Local, |core, _, intent: WorkspaceIntent| {
        async move {
            super::check_draft(&intent)?;
            core.workspace.commit(intent).map_err(coded)
        }
        .boxed()
    })
}

fn course_catalog() -> Vec<Operation> {
    vec![
        on_core(
            "courses",
            "search",
            "Search the year's course catalog",
            Level::Read,
            |core, _, request: FinderRequest| {
                async move { core.finder_query(request).map_err(coded) }.boxed()
            },
        ),
        on_core(
            "courses",
            "syllabus",
            "A course's syllabus: grading, prerequisites, lessons and books, or why there is none to read",
            Level::Network,
            |core, _, SyllabusLink { url }| {
                async move { core.course_syllabus(&url).await.map_err(coded) }.boxed()
            },
        ),
    ]
}

/// The person's own records whole, and how fresh the school's are.
fn own_records() -> Vec<Operation> {
    vec![
        on_core(
            "backup",
            "export",
            "The person's own records as a backup file holds them",
            Level::Read,
            |core, _, NoArguments {}| {
                let backup = BackupService::new(core.store.clone());
                async move { backup.snapshot().map_err(coded) }.boxed()
            },
        ),
        on_core(
            "sync",
            "status",
            "When each kind of school data was last read and is next due",
            Level::Read,
            |core, _, NoArguments {}| async move { Ok(core.sync_snapshot().await) }.boxed(),
        ),
    ]
}

fn materials() -> Vec<Operation> {
    vec![
        in_folder(
            "materials",
            "folder",
            "The folder course files and notes are kept in",
            Level::Read,
            |files, NoArguments {}| async move { files.info().map_err(coded) },
        ),
        in_folder(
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
        ),
    ]
}

fn notes() -> Vec<Operation> {
    vec![
        in_folder(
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
        ),
        in_folder(
            "notes",
            "read",
            "One note with its text",
            Level::Read,
            |files, note: NoteKey| async move {
                let folder = lesson(note.course_id, note.section_id);
                let notes = files.notes().map_err(coded)?;
                notes.read(files.store(), folder, note.id).map_err(coded)
            },
        ),
        in_folder(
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
                    .save(files.store(), folder, note.id.unwrap_or_default(), note.text)
                    .map_err(coded)
            },
        ),
        in_folder(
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
        ),
    ]
}

#[cfg(feature = "campus-printer")]
fn campus_printer() -> Vec<Operation> {
    vec![on_core(
        "campus-printer",
        "status",
        "Whose student ID campus print jobs bill, whether the printer answers on this network, and whether the system has the app's printer queue",
        Level::Read,
        |core, _, NoArguments {}| async move { Ok(core.campus_printer_status().await) }.boxed(),
    )]
}

fn reset_previews() -> Vec<Operation> {
    variants("reset-preview", Level::Read, |core, _, scope: ResetScope| {
        async move { core.reset_preview(scope).await.map_err(coded) }.boxed()
    })
}

#[derive(Deserialize, JsonSchema)]
pub(super) struct NoArguments {}

#[derive(Deserialize, JsonSchema)]
struct SyllabusLink {
    /// The course's `syllabusUrl`, as `courses.search` and
    /// `query.course-detail` answer it.
    url: String,
}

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
