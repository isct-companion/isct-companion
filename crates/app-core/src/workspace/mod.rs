//! User intents.
//!
//! An intent reads its declared fields and writes them under one SQLite
//! IMMEDIATE transaction. A form checks the displayed row's full edit version
//! under that lock. The commit tells shells which queries to refresh
//! (`approach/single-commit-path-events`).

mod calendar;
mod catalog;
mod courses;
mod custom_deadlines;

pub(crate) use calendar::set_assignment_mark;
use calendar::*;
use catalog::*;
pub(crate) use catalog::{
    catalog_instructor_names, catalog_meetings, meetings_from_grid, planned_catalog_course,
};
#[cfg(feature = "agent")]
pub(crate) use catalog::{plan_catalog_courses, remove_catalog_plans};
use courses::*;
use custom_deadlines::*;

use crate::data::{DataError, DataStore, WorkspaceWrite};
use crate::schedule::{ClassDayDraft, ClassGroup, LessonAnchor, Preference, RecentKind};
use crate::study_profile::StudyEnrollment;
use crate::workspace_changes::{self, WorkspaceChange};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};
#[cfg(feature = "ts")]
use ts_rs::TS;
use uuid::Uuid;

/// A committed intent as a shell that caches query answers hears it: what
/// the commit changed and the commit's sequence.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceCommit {
    /// As in a `workspace-changed` event of the same commit.
    pub changes: Vec<WorkspaceChange>,
    /// `DataStore::commit_seq` after the commit.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub seq: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum WorkspaceIntent {
    /// Settings a phone changed together (`schedule::Preference`).
    SetPreferences {
        changes: Vec<Preference>,
    },
    /// The settings a form was shown and what it left. Only the fields that
    /// differ are stored (a field dropped or set to null is cleared), so two
    /// devices or forms editing different fields do not undo each other; a
    /// field stored differently from what the form was shown is a conflict.
    /// A command setting named fields unconditionally omits the baseline.
    UpdateSettings {
        #[cfg_attr(feature = "ts", ts(optional, type = "Partial<Settings>"))]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shown: Option<Value>,
        #[cfg_attr(feature = "ts", ts(type = "Partial<Settings>"))]
        edited: Value,
    },
    SetAdmissionYear {
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        admission_year: Option<i32>,
    },
    /// Saves the guide cohort and the complete, ordered degree-stage history.
    /// `admissionYear` remains a reference-data cohort and never implies a
    /// degree stage.
    SetStudyProfile {
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        admission_year: Option<i32>,
        study_enrollments: Vec<StudyEnrollment>,
    },
    /// The academic profile a form was shown and what it left; stored like
    /// `UpdateSettings`.
    EditAcademicProfile {
        #[cfg_attr(feature = "ts", ts(type = "AcademicProfile"))]
        shown: Value,
        #[cfg_attr(feature = "ts", ts(type = "AcademicProfile"))]
        edited: Value,
    },
    SelectTerm {
        term_id: String,
    },
    AddTerm {
        term_id: String,
    },
    RemoveTerm {
        term_id: String,
    },
    SaveCourse {
        #[cfg_attr(feature = "ts", ts(type = "unknown"))]
        draft: Value,
        term_id: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        editing: Option<EditedRow>,
    },
    DeleteCourseBatch {
        courses: Vec<EditedRow>,
    },
    RemoveCatalogPlans {
        course_ids: Vec<String>,
        term_id: String,
    },
    EditCourseBatch {
        course_ids: Vec<String>,
        changes: CourseBatchChanges,
    },
    SetCourseOnTimetable {
        course_id: String,
        on_timetable: bool,
    },
    AddCatalogCourses {
        term_id: String,
        #[cfg_attr(feature = "ts", ts(type = "unknown[]"))]
        offerings: Vec<Value>,
    },
    UndoCatalogCourses {
        term_id: String,
        offering_ids: Vec<String>,
    },
    SaveEvent {
        #[cfg_attr(feature = "ts", ts(type = "unknown"))]
        draft: Value,
        term_id: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        editing: Option<EditedRow>,
    },
    DeleteEvent {
        event: EditedRow,
    },
    /// Copies every weekly event of `from_term_id` into `term_id`.
    CopyEvents {
        from_term_id: String,
        term_id: String,
    },
    SaveCalendarException {
        #[cfg_attr(feature = "ts", ts(type = "unknown"))]
        draft: Value,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        editing: Option<EditedRow>,
    },
    /// Deletes the exception as the editor opened on it.
    DeleteCalendarException {
        exception: EditedRow,
    },
    SetSubscription {
        subscription_kind: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        enabled: Option<bool>,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        url: Option<String>,
    },
    DeleteSubscription {
        subscription_id: String,
    },
    SaveScheduleOverride {
        #[cfg_attr(feature = "ts", ts(type = "unknown"))]
        draft: Value,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        editing: Option<EditedRow>,
    },
    /// Replaces an exam's personal date, time and room. A field that is
    /// empty or equals the published value follows the source.
    EditExam {
        exam_key: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        date: Option<String>,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        start_time: Option<String>,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        end_time: Option<String>,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        room: Option<String>,
        /// Only when the values differ from what the exam shows: an unchanged
        /// form saved for another reason must not settle a published-timetable
        /// conflict as the person's own.
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        if_changed: bool,
    },
    /// Marks one calendar session (`Occurrence.key`) as an exam, a quiz,
    /// cancelled (休講) or a normal class. The mark outranks every published
    /// source; marking a session what its sources already make it removes
    /// the mark.
    MarkSession {
        key: String,
        #[cfg_attr(
            feature = "ts",
            ts(type = "\"exam\" | \"quiz\" | \"cancelled\" | \"class\"")
        )]
        mark: String,
    },
    /// Puts back the session's record exactly as the last `MarkSession` on
    /// it found it, an exam's own date, time and room included. Like the
    /// shells' Undo toast it lasts for this session only.
    UndoMarkSession {
        key: String,
    },
    /// Links an exam to a course of its quarter, or to none. Choosing the
    /// course matching would pick returns the exam to automatic matching.
    LinkExam {
        exam_key: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        course_id: Option<String>,
    },
    /// Deletes an exam from the user's schedule: a marked class session
    /// loses its mark, a published exam is unlinked from its course.
    /// `MarkSession` or `LinkExam` with the previous value restores it.
    RemoveExam {
        exam_key: String,
    },
    DeleteScheduleOverride {
        override_id: String,
    },
    SetScheduledTaskEnabled {
        task_id: String,
        enabled: bool,
    },
    RecordScheduledTaskRun {
        task_id: String,
        occurrence_at: String,
        run_at: String,
        result: String,
    },
    SaveIntensiveSchedule {
        course_id: String,
        #[cfg_attr(feature = "ts", ts(type = "unknown"))]
        draft: Value,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        editing: Option<EditedRow>,
    },
    SetAssignmentMark {
        assignment_id: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        hidden: Option<bool>,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        pinned: Option<bool>,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        completed_at: Option<String>,
    },
    /// Adds a deadline of the person's own, or edits one (`existingId`, its
    /// assignment id). It belongs to no quarter: it is listed until it is
    /// completed, hidden or deleted. `dueAt` is RFC 3339; `url` an http(s)
    /// page it opens in the school browser.
    SaveCustomDeadline {
        title: String,
        due_at: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        course_id: Option<String>,
        /// A school-catalog course instead of one of the person's
        /// (`DeadlineCourseSearch::catalog`).
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        course_code: Option<String>,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        course_title: Option<String>,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        url: Option<String>,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        existing_id: Option<String>,
    },
    /// Completes a deadline the person added, or reopens it; completing one
    /// of no course of theirs (その他) deletes it.
    SetCustomDeadlineDone {
        assignment_id: String,
        done: bool,
    },
    DeleteCustomDeadline {
        assignment_id: String,
    },
    /// Sets the lesson of one class (`ClassLesson.occurrence`, any class of
    /// the course's quarters); later classes count on from it
    /// (slotledger `3eb157`).
    RecordLesson {
        course_id: String,
        occurrence: String,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        section_id: u64,
    },
    /// Takes back the lesson the person set for one class, which then counts
    /// on like the others.
    RemoveLessonMark {
        course_id: String,
        occurrence: String,
    },
    /// Replaces every lesson the person set for the course: an empty list
    /// clears them, and Undo puts back `CourseContent.marks` as read before
    /// a change.
    SetLessonMarks {
        course_id: String,
        marks: Vec<LessonAnchor>,
    },
    /// Saves the class-days editor's draft at once (slotledger `3eb157`):
    /// added dates, then each session's type as the timetable's mark sets
    /// it. `UndoClassDays` puts back what it changed.
    EditClassDays {
        course_id: String,
        draft: ClassDayDraft,
    },
    /// Puts the course's class days back exactly as the last `EditClassDays`
    /// on it found them. Like the shells' Undo toast it lasts for this
    /// session only.
    UndoClassDays {
        course_id: String,
    },
    MarkTimetableReviewed,
    /// Opening an item of Today's recent list: it stops being new until it
    /// changes again.
    MarkRecentSeen {
        list: RecentKind,
        id: String,
    },
    /// Today's read all: every item new now stops being new until it changes
    /// again, including those past the few Today shows.
    MarkAllRecentSeen,
    /// Chooses (or clears) the 物理学演習・実験 group of one semester,
    /// such as "2026-3Q4Q".
    SetClassGroup {
        semester: String,
        group: Option<ClassGroup>,
    },
    /// Closes a closable alert on this device; it stays closed.
    DismissAnnouncement {
        id: String,
    },
}

/// The row a form edits, as the form was opened on it. The save is refused
/// when the row changed or was deleted since
/// (`approach/single-commit-path-events`).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct EditedRow {
    pub id: String,
    pub version: String,
}

impl EditedRow {
    /// `row` as Core reads it now, for a write Core decides itself.
    pub(crate) fn current(row: &Value) -> Result<Self, DataError> {
        Ok(Self {
            id: string(row, "id")?.to_string(),
            version: string(row, "editVersion")?.to_owned(),
        })
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct CourseBatchChanges {
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub language: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub instructor: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub credits: Option<f64>,
}

#[cfg(feature = "ts")]
pub fn declarations(cfg: &ts_rs::Config) -> Vec<String> {
    vec![
        WorkspaceCommit::decl(cfg),
        WorkspaceIntent::decl(cfg),
        EditedRow::decl(cfg),
        CourseBatchChanges::decl(cfg),
        WorkspaceChange::decl(cfg),
    ]
}

/// What intents that agent tools share read (`DataStore::agent_write`).
pub(crate) mod reads {
    use crate::workspace_changes::WorkspaceChange::{self, *};

    pub(crate) const EVENTS: &[WorkspaceChange] = &[Events];
    pub(crate) const ASSIGNMENT_MARKS: &[WorkspaceChange] = &[Assignments];
    /// Placing catalog offerings: the timetable a plan joins, the person's
    /// study history and the catalog rows the eligibility rules read.
    pub(crate) const CATALOG_PLANS: &[WorkspaceChange] =
        &[Courses, Registrations, Finder, Calendar, Grades, Plans];
}

impl WorkspaceIntent {
    /// The records the intent decides with, as the change names that feed
    /// them (`WorkspaceQuery::reads`); only their fields are read for it
    /// (`DataStore::workspace_write`). Settings, terms, the selected and
    /// current term and the calendar always come along.
    pub(crate) fn reads(&self) -> &'static [WorkspaceChange] {
        use WorkspaceChange::*;
        match self {
            Self::UpdateSettings { .. }
            | Self::SetPreferences { .. }
            | Self::SetAdmissionYear { .. }
            | Self::SetStudyProfile { .. }
            | Self::SelectTerm { .. }
            | Self::AddTerm { .. }
            | Self::RemoveTerm { .. }
            | Self::UndoCatalogCourses { .. }
            | Self::MarkTimetableReviewed
            | Self::DismissAnnouncement { .. }
            | Self::SetClassGroup { .. } => &[],
            Self::EditAcademicProfile { .. } => &[],
            Self::SaveCalendarException { .. }
            | Self::DeleteCalendarException { .. }
            | Self::SaveScheduleOverride { .. }
            | Self::DeleteScheduleOverride { .. } => &[Calendar],
            Self::SetCourseOnTimetable { .. }
            | Self::RecordLesson { .. }
            | Self::RemoveLessonMark { .. }
            | Self::SetLessonMarks { .. } => &[Courses],
            Self::SaveCourse { .. }
            | Self::DeleteCourseBatch { .. }
            | Self::RemoveCatalogPlans { .. }
            | Self::EditCourseBatch { .. } => &[Courses, Plans],
            Self::SaveIntensiveSchedule { .. } => &[Courses, Calendar],
            Self::AddCatalogCourses { .. } => reads::CATALOG_PLANS,
            Self::SaveEvent { .. } | Self::DeleteEvent { .. } | Self::CopyEvents { .. } => {
                reads::EVENTS
            }
            Self::SetSubscription { .. } | Self::DeleteSubscription { .. } => &[Subscriptions],
            Self::SetScheduledTaskEnabled { .. } | Self::RecordScheduledTaskRun { .. } => {
                &[ScheduledTasks]
            }
            Self::SetAssignmentMark { .. } => reads::ASSIGNMENT_MARKS,
            // A deadline the person adds names one of their courses, which
            // also decides whether it is その他.
            Self::SaveCustomDeadline { .. }
            | Self::SetCustomDeadlineDone { .. }
            | Self::DeleteCustomDeadline { .. } => &[Courses, Assignments],
            Self::MarkRecentSeen { .. } | Self::MarkAllRecentSeen => {
                &[Courses, Materials, Assignments]
            }
            // A session or exam is found on the dated agenda.
            Self::EditExam { .. }
            | Self::MarkSession { .. }
            | Self::UndoMarkSession { .. }
            | Self::EditClassDays { .. }
            | Self::UndoClassDays { .. }
            | Self::LinkExam { .. }
            | Self::RemoveExam { .. } => &[
                Courses,
                Registrations,
                Finder,
                Calendar,
                Plans,
                Events,
                Subscriptions,
                Exams,
            ],
        }
    }
}

#[derive(Clone)]
pub struct WorkspaceService {
    store: DataStore,
    /// What the last undoable intents changed, so their Undo reverses
    /// exactly that. Like the shells' undo toasts it lasts for this session
    /// only.
    undo: Arc<Mutex<UndoReceipts>>,
}

#[derive(Clone, Default)]
struct UndoReceipts {
    /// What the last `AddCatalogCourses` placed and replaced.
    catalog: Option<CatalogAddReceipt>,
    /// The session the last `MarkSession` changed and its record before.
    session: Option<SessionMarkReceipt>,
    /// What the last `EditClassDays` changed and how it was before.
    class_days: Option<ClassDaysReceipt>,
}

#[derive(Clone)]
struct ClassDaysReceipt {
    course_id: String,
    /// Each session the draft marked and its record before.
    rows: Vec<(String, Option<Value>)>,
    /// The course's added dates before.
    extra: Vec<String>,
}

#[derive(Clone)]
struct SessionMarkReceipt {
    key: String,
    /// The record's own fields, without its storage identity; `None` when
    /// the session had no record.
    row: Option<Value>,
}

impl WorkspaceService {
    pub fn new(store: DataStore) -> Self {
        Self {
            store,
            undo: Arc::default(),
        }
    }

    /// Applies `intent` and returns what it changed, for a shell that
    /// queries again what reads those changes.
    pub fn mutate_commit(&self, intent: WorkspaceIntent) -> Result<WorkspaceCommit, DataError> {
        // The receipt and database change are one operation. A second caller
        // can see the new database state before this call returns; keep it
        // from copying the preceding receipt or overwriting the new one.
        let mut receipt = self.undo.lock().unwrap_or_else(PoisonError::into_inner);
        let mut undo = receipt.clone();
        let reads = intent.reads();
        let ((), seq, tables) = self.store.workspace_write(
            crate::data::WorkspaceChangeSource::UserIntent,
            reads,
            |write, current, school| apply_intent(write, current, school, intent, &mut undo),
        )?;
        // Only a committed add or undo changes what Undo reverses.
        *receipt = undo;
        Ok(WorkspaceCommit {
            changes: workspace_changes::changes_for(&tables)
                .into_iter()
                .collect(),
            seq,
        })
    }
}

/// Saves one weekly personal event in `term_id` and returns its id. Shared
/// by the `SaveEvent` intent and agent tools, so both meet one set of rules
/// (`data::records::validate_local_record`).
pub(crate) fn save_event(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    draft: &Value,
    term_id: &str,
    editing: Option<EditedRow>,
) -> Result<String, DataError> {
    validate_term(term_id)?;
    let mut row = Map::new();
    for key in ["title", "room", "days", "startTime", "endTime", "color"] {
        row.insert(key.into(), draft.get(key).cloned().unwrap_or(Value::Null));
    }
    if let Some(Value::String(title)) = row.get_mut("title") {
        *title = title.trim().to_string();
    }
    if row.get("color").is_none_or(Value::is_null) {
        let color = crate::schedule::event_color(&Value::Object(row.clone()));
        row.insert("color".into(), Value::String(color));
    }
    match row.get_mut("room") {
        Some(Value::String(room)) => *room = room.trim().to_string(),
        Some(room) => *room = Value::String(String::new()),
        None => {}
    }
    if let Some(Value::Array(days)) = row.get_mut("days") {
        days.sort_by_key(|day| day.as_u64());
        days.dedup();
    }
    save_simple_record(
        write,
        current,
        "events",
        "personal_events",
        Value::Object(row),
        editing,
        |row| {
            row.insert("kind".into(), Value::String("event".into()));
            row.insert("termId".into(), Value::String(term_id.into()));
            Ok(())
        },
    )
}

pub(crate) fn delete_event(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    event_id: &str,
) -> Result<(), DataError> {
    delete_visible(write, current, "events", "personal_events", event_id)
}

/// Copies the weekly events of one quarter into another, for a new quarter
/// that keeps last quarter's fixed meetings.
fn copy_events(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    from_term_id: &str,
    term_id: &str,
) -> Result<(), DataError> {
    validate_term(from_term_id)?;
    if from_term_id == term_id {
        return Err("events cannot be copied into their own quarter".into());
    }
    let events: Vec<Value> = rows(current, "events")?
        .filter(|row| {
            row.get("deletedAt").is_none()
                && object_string(row, "termId").as_deref() == Some(from_term_id)
        })
        .cloned()
        .collect();
    if events.is_empty() {
        return Err("that quarter has no weekly events".into());
    }
    for event in events {
        save_event(write, current, &event, term_id, None)?;
    }
    Ok(())
}

fn apply_intent(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    school: &crate::schedule::SchoolReads,
    intent: WorkspaceIntent,
    undo: &mut UndoReceipts,
) -> Result<(), DataError> {
    match intent {
        WorkspaceIntent::SetPreferences { changes } => {
            let mut settings = current
                .get("settings")
                .cloned()
                .unwrap_or_else(|| json!({}));
            for change in changes {
                crate::data::apply_preferences(&mut settings, change.patch());
            }
            write.save_settings(&settings)
        }
        WorkspaceIntent::UpdateSettings { shown, edited } => {
            let mut settings = current
                .get("settings")
                .cloned()
                .unwrap_or_else(|| json!({}));
            if let Some(shown) = shown {
                crate::data::apply_form_edit(&mut settings, &shown, &edited, "settings")?;
            } else {
                if !edited.is_object() {
                    return Err("settings must be an object".into());
                }
                crate::data::apply_preferences(&mut settings, edited);
            }
            write.save_settings(&settings)
        }
        WorkspaceIntent::SetAdmissionYear { admission_year } => {
            let profile = academic_profile_with_admission_year(current, admission_year)?;
            write.save_setting("academicProfile", &Value::Object(profile))
        }
        WorkspaceIntent::SetStudyProfile {
            admission_year,
            mut study_enrollments,
        } => {
            crate::study_profile::canonicalize_study_enrollments(&mut study_enrollments)
                .map_err(|error| DataError::InvalidInput(error.to_string()))?;
            let mut profile = academic_profile_with_admission_year(current, admission_year)?;
            profile.insert(
                "studyEnrollments".into(),
                serde_json::to_value(study_enrollments)?,
            );
            write.save_setting("academicProfile", &Value::Object(profile))
        }
        WorkspaceIntent::EditAcademicProfile { shown, edited } => {
            let mut profile = current
                .get("academicProfile")
                .cloned()
                .unwrap_or_else(|| json!({}));
            crate::data::apply_form_edit(&mut profile, &shown, &edited, "academic profile")?;
            write.save_setting("academicProfile", &profile)
        }
        WorkspaceIntent::SelectTerm { term_id } => {
            validate_term(&term_id)?;
            write.save_setting("selectedTerm", &Value::String(term_id))
        }
        WorkspaceIntent::AddTerm { term_id } => edit_terms(write, current, term_id, true),
        WorkspaceIntent::RemoveTerm { term_id } => edit_terms(write, current, term_id, false),
        WorkspaceIntent::SaveCourse {
            draft,
            term_id,
            editing,
        } => save_course(write, current, draft, term_id, editing),
        WorkspaceIntent::DeleteCourseBatch { courses } => {
            delete_course_batch(write, current, courses)
        }
        WorkspaceIntent::RemoveCatalogPlans {
            course_ids,
            term_id,
        } => remove_course_plans_from_term(write, current, &course_ids, &term_id),
        WorkspaceIntent::EditCourseBatch {
            course_ids,
            changes,
        } => edit_course_batch(write, current, course_ids, changes),
        WorkspaceIntent::SetCourseOnTimetable {
            course_id,
            on_timetable,
        } => set_course_on_timetable(write, current, &course_id, on_timetable),
        WorkspaceIntent::AddCatalogCourses { term_id, offerings } => {
            undo.catalog = Some(add_catalog_courses(write, current, &term_id, offerings)?);
            Ok(())
        }
        WorkspaceIntent::UndoCatalogCourses {
            term_id,
            offering_ids,
        } => {
            let receipt = undo.catalog.take();
            undo_catalog_courses(write, &term_id, offering_ids, receipt)
        }
        WorkspaceIntent::SaveEvent {
            draft,
            term_id,
            editing,
        } => save_event(write, current, &draft, &term_id, editing).map(|_| ()),
        WorkspaceIntent::DeleteEvent { event } => {
            edited_row(current, "events", &event)?;
            delete_event(write, current, &event.id)
        }
        WorkspaceIntent::CopyEvents {
            from_term_id,
            term_id,
        } => copy_events(write, current, &from_term_id, &term_id),
        WorkspaceIntent::SaveCalendarException { draft, editing } => {
            save_calendar_exception(write, current, draft, editing)
        }
        WorkspaceIntent::DeleteCalendarException { exception } => {
            edited_row(current, "exceptions", &exception)?;
            write
                .delete("calendar_exceptions", &exception.id, None)
                .map(|_| ())
        }
        WorkspaceIntent::SetSubscription {
            subscription_kind,
            enabled,
            url,
        } => set_subscription(write, current, subscription_kind, enabled, url),
        WorkspaceIntent::DeleteSubscription { subscription_id } => delete_visible(
            write,
            current,
            "subscriptions",
            "subscriptions",
            &subscription_id,
        ),
        WorkspaceIntent::SaveScheduleOverride { draft, editing } => {
            if draft["targetKind"] == "exam" {
                return Err(DataError::InvalidInput(
                    "Use editExam or linkExam to change an exam.".into(),
                ));
            }
            save_simple_record(
                write,
                current,
                "scheduleOverrides",
                "schedule_overrides",
                draft,
                editing,
                |_| Ok(()),
            )
            .map(|_| ())
        }
        WorkspaceIntent::EditExam {
            exam_key,
            date,
            start_time,
            end_time,
            room,
            if_changed,
        } => {
            let correction = crate::schedule::ExamCorrection {
                date,
                start_time,
                end_time,
                room,
            };
            if if_changed
                && !crate::schedule::correction_changes_exam(
                    current,
                    school,
                    &exam_key,
                    &correction,
                )
            {
                return Ok(());
            }
            let row =
                crate::schedule::corrected_exam_override(current, school, &exam_key, correction)?;
            save_exam_override(write, current, school, &exam_key, row)
        }
        WorkspaceIntent::MarkSession { key, mark } => {
            let before = session_record(current, &key)?;
            let row = crate::schedule::marked_session_override(current, school, &key, &mark)?;
            save_exam_override(write, current, school, &key, row)?;
            undo.session = Some(SessionMarkReceipt { key, row: before });
            Ok(())
        }
        WorkspaceIntent::UndoMarkSession { key } => {
            let receipt = undo
                .session
                .take_if(|receipt| receipt.key == key)
                .ok_or_else(|| {
                    DataError::InvalidInput("nothing to undo for this session".into())
                })?;
            save_exam_override(write, current, school, &key, receipt.row)
        }
        WorkspaceIntent::LinkExam {
            exam_key,
            course_id,
        } => {
            let row = crate::schedule::linked_exam_override(
                current,
                school,
                &exam_key,
                course_id.as_deref().filter(|id| !id.is_empty()),
            )?;
            save_exam_override(write, current, school, &exam_key, row)
        }
        WorkspaceIntent::RemoveExam { exam_key } => {
            let row = crate::schedule::removed_exam_override(current, school, &exam_key)?;
            save_exam_override(write, current, school, &exam_key, row)
        }
        WorkspaceIntent::DeleteScheduleOverride { override_id } => delete_visible(
            write,
            current,
            "scheduleOverrides",
            "schedule_overrides",
            &override_id,
        ),
        WorkspaceIntent::SetScheduledTaskEnabled { task_id, enabled } => {
            set_scheduled_task_enabled(write, current, &task_id, enabled)
        }
        WorkspaceIntent::RecordScheduledTaskRun {
            task_id,
            occurrence_at,
            run_at,
            result,
        } => record_scheduled_task_run(write, current, &task_id, occurrence_at, run_at, result),
        WorkspaceIntent::SaveIntensiveSchedule {
            course_id,
            draft,
            editing,
        } => save_intensive(write, current, &course_id, draft, editing),
        WorkspaceIntent::SetAssignmentMark {
            assignment_id,
            hidden,
            pinned,
            completed_at,
        } => set_assignment_mark(write, current, &assignment_id, hidden, pinned, completed_at),
        WorkspaceIntent::SaveCustomDeadline {
            title,
            due_at,
            course_id,
            course_code,
            course_title,
            url,
            existing_id,
        } => save_custom_deadline(
            write,
            current,
            CustomDeadlineDraft {
                title,
                due_at,
                course_id,
                course_code,
                course_title,
                url,
            },
            existing_id,
        ),
        WorkspaceIntent::SetCustomDeadlineDone {
            assignment_id,
            done,
        } => set_custom_deadline_done(write, current, &assignment_id, done),
        WorkspaceIntent::DeleteCustomDeadline { assignment_id } => {
            delete_custom_deadline(write, current, &assignment_id)
        }
        WorkspaceIntent::RecordLesson {
            course_id,
            occurrence,
            section_id,
        } => record_lesson(write, current, &course_id, occurrence, section_id),
        WorkspaceIntent::RemoveLessonMark {
            course_id,
            occurrence,
        } => remove_lesson_mark(write, current, &course_id, &occurrence),
        WorkspaceIntent::SetLessonMarks { course_id, marks } => {
            set_lesson_marks(write, current, &course_id, marks)
        }
        WorkspaceIntent::EditClassDays { course_id, draft } => {
            let course = visible_row(current, "courses", &course_id)
                .ok_or_else(|| "course was not found".to_string())?;
            let receipt = ClassDaysReceipt {
                extra: crate::schedule::extra_class_dates(course)
                    .map(str::to_owned)
                    .collect(),
                rows: draft
                    .marks
                    .iter()
                    .map(|mark| Ok((mark.key.clone(), session_record(current, &mark.key)?)))
                    .collect::<Result<_, DataError>>()?,
                course_id: course_id.clone(),
            };
            edit_class_days(write, current, school, &course_id, &draft)?;
            undo.class_days = Some(receipt);
            Ok(())
        }
        WorkspaceIntent::UndoClassDays { course_id } => {
            let receipt = undo
                .class_days
                .take_if(|receipt| receipt.course_id == course_id)
                .ok_or_else(|| DataError::InvalidInput("nothing to undo for this course".into()))?;
            let course = visible_row(current, "courses", &course_id)
                .ok_or_else(|| "course was not found".to_string())?;
            put_course_override(write, course, [("extraClasses", json!(receipt.extra))])?;
            for (key, row) in receipt.rows {
                save_exam_override(write, current, school, &key, row)?;
            }
            Ok(())
        }
        WorkspaceIntent::MarkTimetableReviewed => {
            let mut status = current
                .get("importStatus")
                .cloned()
                .unwrap_or_else(|| json!({}));
            object_mut(&mut status, "import status")?.insert(
                "timetableReviewedAt".into(),
                Value::String(
                    crate::clock::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                ),
            );
            write.save_setting("importStatus", &status)
        }
        WorkspaceIntent::MarkRecentSeen { list, id } => {
            let version = crate::schedule::recent_version(current, list, &id)
                .ok_or_else(|| DataError::from("recent item was not found"))?
                .to_string();
            save_recent_seen(
                write,
                current,
                [(crate::schedule::recent_key(list, &id), version)],
            )
        }
        WorkspaceIntent::DismissAnnouncement { id } => write.dismiss_announcement(&id),
        WorkspaceIntent::MarkAllRecentSeen => {
            let now = crate::clock::now().fixed_offset();
            save_recent_seen(write, current, crate::schedule::unseen_recent(current, now))
        }
        WorkspaceIntent::SetClassGroup { semester, group } => {
            crate::schedule::validate_semester(&semester)?;
            let mut groups = current
                .get("classGroups")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let groups_object = object_mut(&mut groups, "class groups")?;
            match group {
                Some(group) => {
                    groups_object.insert(semester, serde_json::to_value(group)?);
                }
                None => {
                    groups_object.remove(&semester);
                }
            }
            write.save_setting("classGroups", &groups)
        }
    }
}

fn normalize_language(value: Option<&str>) -> &'static str {
    match value.unwrap_or_default().to_ascii_lowercase().as_str() {
        "ja" | "japanese" | "日本語" => "ja",
        "en" | "english" | "英語" => "en",
        "ja-en" => "ja-en",
        _ => "other",
    }
}

/// Records recent items as seen at the `updatedAt` they were shown for.
fn save_recent_seen(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    seen_now: impl IntoIterator<Item = (String, String)>,
) -> Result<(), DataError> {
    let mut seen = current
        .get("recentSeen")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let entries = object_mut(&mut seen, "recent seen")?;
    // Only items still within the recent window can show again, so
    // older entries are dropped instead of kept forever.
    let since = crate::clock::now() - chrono::Duration::days(crate::schedule::RECENT_DAYS);
    entries.retain(|_, at| {
        at.as_str()
            .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
            .is_some_and(|at| at >= since)
    });
    for (key, version) in seen_now {
        entries.insert(key, Value::String(version));
    }
    write.save_setting("recentSeen", &seen)
}

/// One override per session key: write the new content, or remove the row
/// once nothing personal remains.
/// A session's visible record without its storage identity, as a draft
/// `save_exam_override` writes back.
fn session_record(current: &Value, key: &str) -> Result<Option<Value>, DataError> {
    Ok(rows(current, "scheduleOverrides")?
        .find(|row| {
            row.get("deletedAt").is_none_or(Value::is_null)
                && row.get("targetKey").and_then(Value::as_str) == Some(key)
        })
        .and_then(Value::as_object)
        .map(|row| {
            let mut draft = row.clone();
            for field in ["id", "rev", "updatedAt", "updatedBy", "deletedAt"] {
                draft.remove(field);
            }
            Value::Object(draft)
        }))
}

fn save_exam_override(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    school: &crate::schedule::SchoolReads,
    key: &str,
    row: Option<Value>,
) -> Result<(), DataError> {
    let existing = rows(current, "scheduleOverrides")?.find(|row| {
        row.get("deletedAt").is_none_or(Value::is_null)
            && row.get("targetKey").and_then(Value::as_str) == Some(key)
    });
    // A correction the exam adopted from its renamed row moves to the
    // exam's own key.
    if existing.is_none() {
        if let Some(id) = crate::schedule::adopted_exam_override(current, school, key) {
            delete_visible(
                write,
                current,
                "scheduleOverrides",
                "schedule_overrides",
                &id,
            )?;
        }
    }
    match (row, existing) {
        (Some(row), Some(existing)) => save_simple_record(
            write,
            current,
            "scheduleOverrides",
            "schedule_overrides",
            row,
            Some(EditedRow::current(existing)?),
            |_| Ok(()),
        )
        .map(|_| ()),
        // Without an id the store reuses the key's deleted row, if any:
        // target keys are unique, tombstones included.
        (Some(row), None) => write.put("schedule_overrides", row, None).map(|_| ()),
        (None, Some(existing)) => delete_visible(
            write,
            current,
            "scheduleOverrides",
            "schedule_overrides",
            string(existing, "id")?,
        ),
        (None, None) => Ok(()),
    }
}

fn rows<'a>(
    workspace: &'a Value,
    field: &str,
) -> Result<impl Iterator<Item = &'a Value>, DataError> {
    workspace
        .get(field)
        .and_then(Value::as_array)
        .map(|rows| rows.iter())
        .ok_or_else(|| format!("workspace {field} must be an array").into())
}

/// The row a form edits, still live. A target deleted since the form opened
/// is a conflict, not a row to bring back.
fn edited_row<'a>(
    workspace: &'a Value,
    field: &str,
    editing: &EditedRow,
) -> Result<&'a Value, DataError> {
    visible_row(workspace, field, &editing.id)
        .filter(|row| row["editVersion"].as_str() == Some(editing.version.as_str()))
        .ok_or_else(|| DataError::conflict(format!("{field}/{} changed elsewhere", editing.id)))
}

fn visible_row<'a>(workspace: &'a Value, field: &str, id: &str) -> Option<&'a Value> {
    workspace.get(field)?.as_array()?.iter().find(|row| {
        row.get("id").and_then(Value::as_str) == Some(id)
            && row.get("deletedAt").is_none_or(Value::is_null)
    })
}

fn revision(value: &Value) -> Option<u64> {
    value.get("rev").and_then(Value::as_u64)
}
fn string<'a>(value: &'a Value, key: &str) -> Result<&'a str, DataError> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("record is missing {key}").into())
}
fn object_string(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_string)
}
fn require_object<'a>(value: &'a Value, label: &str) -> Result<&'a Map<String, Value>, DataError> {
    value
        .as_object()
        .ok_or_else(|| format!("{label} must be an object").into())
}
fn academic_profile_with_admission_year(
    current: &Value,
    admission_year: Option<i32>,
) -> Result<serde_json::Map<String, Value>, DataError> {
    let mut profile = current
        .get("academicProfile")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let profile = object_mut(&mut profile, "academic profile")?;
    match admission_year {
        Some(year) => {
            profile.insert("admissionYear".into(), Value::from(year));
        }
        None => {
            profile.remove("admissionYear");
        }
    }
    Ok(std::mem::take(profile))
}

fn object_mut<'a>(
    value: &'a mut Value,
    label: &str,
) -> Result<&'a mut Map<String, Value>, DataError> {
    value
        .as_object_mut()
        .ok_or_else(|| format!("{label} must be an object").into())
}

// Other modules' tests read back writes through its `ReadBack`.
#[cfg(test)]
#[path = "../tests/workspace.rs"]
pub(crate) mod tests;
