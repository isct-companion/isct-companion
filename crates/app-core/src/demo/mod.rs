//! The website screenshot scene, written into an empty store: a fictional
//! second-year Computer Science student on Thursday 2026-07-23 at 10:20 JST,
//! in 2026 2Q.
//!
//! Only a `demo` build (`yarn desktop:demo` or the iOS `Demo`
//! configuration, the separate debug app `app.isctcompanion.demo`) compiles
//! this. Its clock starts at `scene_start` (`app_infra::clock`), its school
//! accounts read as signed in (`SchoolAuthService::demo`), its HTTP clients
//! reach only public data and announcements (`app_infra::http`), and [`seed`]
//! writes `scene.json` once, through the same ingest functions and intents a
//! real sync and real edits use. Course codes, the calendar and exams are
//! public; everything personal (names, notes, past-exam files) is made up.

use crate::{workspace::WorkspaceIntent, Core};
use app_infra::clock;
use app_local::{
    files::{
        materials::{course_folder, material_path},
        notes::CourseFolder,
    },
    ingest::lms::{apply_lms_assign, apply_lms_course, apply_lms_deadlines, apply_lms_enrolment},
    store::{sync_state, DataError, DataStore, WorkspaceChangeSource},
};
use app_rules::school::lms::{LmsAssignStates, LmsCourseContent, LmsDeadlines, LmsEnrolment};
use app_rules::{freshness::Key, workspace::records::EditedRow};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// The search-algorithms slides the scene's lecture 11 opens.
const SAMPLE_PDF: &[u8] = include_bytes!("search-algorithms.pdf");

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Scene {
    offerings: Vec<Value>,
    enrolment: LmsEnrolment,
    contents: Vec<LmsCourseContent>,
    deadlines: LmsDeadlines,
    assign: Vec<LmsAssignStates>,
    intents: Vec<WorkspaceIntent>,
    department_id: String,
    /// Course colours by LMS course id.
    colors: BTreeMap<u64, String>,
    /// Course outlines read again after everything above was seen: what
    /// Today lists as new.
    fresh: Vec<LmsCourseContent>,
    materials: Vec<Material>,
    notes: Vec<Note>,
}

/// A downloaded course file: the scene's sample PDF at `url`'s local path.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Material {
    lms_course: u64,
    url: url::Url,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Note {
    lms_course: u64,
    /// The LMS section id the note belongs to.
    section: u64,
    text: String,
}

fn scene() -> Result<&'static Scene, String> {
    static SCENE: OnceLock<Result<Scene, String>> = OnceLock::new();
    SCENE
        .get_or_init(|| {
            serde_json::from_str(include_str!("scene.json"))
                .map_err(|error| format!("demo scene.json: {error}"))
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// Written into the store's folder once the whole scene is in place.
const SEEDED_MARKER: &str = "demo-scene-seeded";

/// Writes the scene into an empty store. Later launches leave everything as
/// the last session left it. A seed that stopped halfway (the app quit, the
/// disk filled) is refused, not resumed: start over by deleting the demo's
/// data folder.
pub fn seed(core: &Core) -> Result<(), String> {
    let scene = scene()?;
    let store = &core.store;
    let marker = store.paths().root().join(SEEDED_MARKER);
    if marker.exists() {
        return Ok(());
    }
    check_untouched(store)?;

    seed_school(store, scene)?;
    seed_edits(core, scene)?;
    // Read again after everything above was seen.
    school_pull(store, |tx| {
        for content in &scene.fresh {
            apply_lms_course(tx, content, clock::now())?;
        }
        Ok(())
    })?;
    seed_files(core, scene)?;
    std::fs::write(&marker, b"").map_err(text)
}

fn check_untouched(store: &DataStore) -> Result<(), String> {
    let started = store
        .write(None, |tx| sync_state::get(tx, &Key::lms_enrolment()))
        .map_err(text)?;
    if started.is_none() {
        return Ok(());
    }
    Err(format!(
        "an earlier launch stopped before the scene was complete; delete {} to start over",
        store.paths().root().display()
    ))
}

/// What the school and its catalog say.
fn seed_school(store: &DataStore, scene: &Scene) -> Result<(), String> {
    store
        .catalog_upsert_offerings(&scene.offerings)
        .map_err(text)?;
    school_pull(store, |tx| {
        let now = clock::now();
        apply_lms_enrolment(tx, &scene.enrolment, now)?;
        for content in &scene.contents {
            apply_lms_course(tx, content, now)?;
        }
        apply_lms_deadlines(tx, &scene.deadlines, now)?;
        for states in &scene.assign {
            apply_lms_assign(tx, states, now)?;
        }
        Ok(())
    })
}

/// What the person changed, and that they have seen everything so far.
fn seed_edits(core: &Core, scene: &Scene) -> Result<(), String> {
    for intent in &scene.intents {
        mutate(core, intent.clone())?;
    }
    for (lms_course, color) in &scene.colors {
        let intent = WorkspaceIntent::SaveCourse {
            draft: json!({"color": color, "onTimetable": true}),
            term_id: "2026-2Q".into(),
            // A new demo store holds no course overlay yet.
            editing: Some(EditedRow {
                id: course_id(&core.store, *lms_course)?,
                version: "missing".into(),
            }),
        };
        mutate(core, intent)?;
    }
    let settings = WorkspaceIntent::UpdateSettings {
        shown: None,
        edited: json!({ "departmentId": scene.department_id }),
    };
    mutate(core, settings)?;
    mutate(core, WorkspaceIntent::MarkAllRecentSeen)
}

/// The downloaded course files and the notes beside them.
fn seed_files(core: &Core, scene: &Scene) -> Result<(), String> {
    let store = &core.store;
    let course_root = core.course_files.root().map_err(text)?;
    for material in &scene.materials {
        let course = course_id(store, material.lms_course)?;
        let folder = course_folder(store, &course).ok_or("demo course has no folder")?;
        let path = material_path(&course_root, &folder, &material.url).map_err(text)?;
        std::fs::write(&path, SAMPLE_PDF).map_err(text)?;
    }
    let notes = core.course_files.notes().map_err(text)?;
    for note in &scene.notes {
        let folder = CourseFolder {
            course_id: course_id(store, note.lms_course)?,
            section: format!("section-{}", note.section),
        };
        notes
            .save(store, folder, String::new(), note.text.clone())
            .map_err(text)?;
    }
    Ok(())
}

fn school_pull(
    store: &DataStore,
    write: impl FnOnce(
        &app_local::store::Transaction<'_>,
    ) -> Result<(), app_local::ingest::lms::IngestError>,
) -> Result<(), String> {
    store
        .write(Some(WorkspaceChangeSource::SchoolPull), write)
        .map_err(text)
}

fn mutate(core: &Core, intent: WorkspaceIntent) -> Result<(), String> {
    core.workspace.commit(intent).map(|_| ()).map_err(text)
}

/// The internal id of the course the LMS lists as `lms_course`.
fn course_id(store: &DataStore, lms_course: u64) -> Result<String, String> {
    store
        .write(None, |tx| {
            app_local::store::course_keys::lookup(tx, &format!("lms:{lms_course}"))
        })
        .map_err(|error: DataError| text(error))?
        .ok_or_else(|| format!("demo LMS course {lms_course} has no course"))
}

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}
