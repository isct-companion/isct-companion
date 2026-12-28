//! The changes a person makes to their own records: one intent each, whichever
//! page, command or agent tool asks. Files, accounts and LMS writes are not
//! here; what a page reads is `read_models`.
//!
//! An intent reads its declared fields and writes them under one SQLite
//! IMMEDIATE transaction. A form checks the displayed row's full edit version
//! under that lock. The commit tells shells which queries to refresh
//! (`approach/single-commit-path-events`).

mod calendar;
mod catalog;
mod courses;
#[cfg(feature = "operations")]
mod drafts;
mod plan;

use app_infra::clock;
use app_local::store::{self, workspace_changes, DataError, DataStore, WorkspaceWrite};
use app_rules::{
    schedule::{
        class_room::RoomScope,
        exams,
        lesson_plan::{ClassDayDraft, LessonAnchor},
        occurrence::{self, SessionDecision},
        school_reads,
    },
    views::{
        preferences::Preference,
        today::{self, RecentKind},
    },
    workspace::{
        changes::WorkspaceChange,
        class_groups::ClassGroup,
        records::{string, EditedRow},
        settings,
        study_profile::StudyEnrollment,
    },
};
use calendar::*;
use catalog::*;
#[cfg(feature = "agent")]
pub(crate) use catalog::{check_new_classes, plan_catalog_courses, remove_catalog_plans};
use courses::*;
use plan::*;
pub use plan::{AdoptedDraft, OfferingRef, PlanEdit, PlanHistoryState};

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
    /// After a plan edit, Undo or Redo: what the planner's Undo and Redo act
    /// on now. `None` after any other intent, which leaves them as they were.
    pub plan_history: Option<PlanHistoryState>,
    /// The step a plan edit recorded, for an Undo of exactly that edit;
    /// `None` when the edit changed nothing, and after any other intent.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub plan_step: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum WorkspaceIntent {
    /// Settings a phone changed together (`Preference`).
    SetPreferences { changes: Vec<Preference> },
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
    /// The term the timetable opens on.
    SelectTerm { term_id: String },
    /// Adds a term to the person's list and opens the timetable on it.
    AddTerm { term_id: String },
    /// Takes a term off the person's list; what is planned in it stays.
    RemoveTerm { term_id: String },
    /// Saves the course editor: a new course of the person's own, or their changes to
    /// the one `editing` names.
    SaveCourse {
        #[cfg_attr(feature = "ts", ts(type = "unknown"))]
        #[cfg_attr(feature = "operations", schemars(with = "drafts::CourseDraft"))]
        draft: Value,
        term_id: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        editing: Option<EditedRow>,
    },
    /// Deletes courses the person made.
    DeleteCourseBatch { courses: Vec<EditedRow> },
    /// Shows a course on the timetable, or leaves it off.
    SetCourseOnTimetable {
        course_id: String,
        on_timetable: bool,
    },
    /// The person's note on a course, which every class of it shows under its
    /// room on the timetable. Empty removes it.
    SetTimetableNote { course_id: String, note: String },
    /// Changes the draft plan, as one step Undo can take back.
    EditPlan { edit: PlanEdit },
    /// Takes back the plan's last step; `step`, when given, must be it.
    #[cfg_attr(feature = "operations", schemars(skip))]
    UndoPlanEdit {
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        step: Option<u64>,
    },
    /// Brings back the step Undo last took back; `step`, when given, must be it.
    #[cfg_attr(feature = "operations", schemars(skip))]
    RedoPlanEdit {
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        step: Option<u64>,
    },
    /// Saves a weekly event: a new one, or the changes to the one `editing` names.
    SaveEvent {
        #[cfg_attr(feature = "ts", ts(type = "unknown"))]
        #[cfg_attr(feature = "operations", schemars(with = "drafts::EventFields"))]
        draft: Value,
        term_id: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        editing: Option<EditedRow>,
    },
    /// Deletes a weekly event.
    DeleteEvent { event: EditedRow },
    /// Copies every weekly event of `from_term_id` into `term_id`.
    CopyEvents {
        from_term_id: String,
        term_id: String,
    },
    /// Saves a date the person set apart: no class, or another weekday's classes.
    SaveCalendarException {
        #[cfg_attr(feature = "ts", ts(type = "unknown"))]
        #[cfg_attr(
            feature = "operations",
            schemars(with = "drafts::CalendarExceptionDraft")
        )]
        draft: Value,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        editing: Option<EditedRow>,
    },
    /// Deletes the exception as the editor opened on it.
    DeleteCalendarException { exception: EditedRow },
    /// Follows a kind of published data or stops.
    SetSubscription {
        subscription_kind: String,
        enabled: bool,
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
        #[cfg_attr(
            feature = "operations",
            schemars(with = "app_rules::schedule::occurrence::SessionMark")
        )]
        mark: String,
    },
    /// Sets the room of the class session `key` names (`Occurrence.key`), for
    /// the classes `scope` names (`ClassRoom::scopes`). Empty follows what the
    /// room would be otherwise: the school's, or the weekly one.
    SetClassRoom {
        key: String,
        room: String,
        scope: RoomScope,
        /// The form's `ClassRoom::seen`: the published room it showed. A room
        /// the school changed since is then the person's to decide.
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        seen: Option<String>,
    },
    /// Settles a change of the person's that waits for them: `review` and
    /// `version` are a `SessionReview`'s `id` and `version`
    /// (`WorkspaceQuery::SessionReviews`). Refused once the review changed.
    DecideSession {
        review: String,
        version: String,
        #[cfg_attr(feature = "ts", ts(type = "SessionDecision"))]
        decision: SessionDecision,
    },
    /// Puts back the session's record exactly as the last `MarkSession` on
    /// it found it, an exam's own date, time and room included. Like the
    /// shells' Undo toast it lasts for this session only.
    #[cfg_attr(feature = "operations", schemars(skip))]
    UndoMarkSession { key: String },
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
    RemoveExam { exam_key: String },
    /// Turns a scheduled task on or off.
    SetScheduledTaskEnabled { task_id: String, enabled: bool },
    /// Saves the dates an intensive course meets on.
    SaveIntensiveSchedule {
        course_id: String,
        #[cfg_attr(feature = "ts", ts(type = "unknown"))]
        #[cfg_attr(feature = "operations", schemars(with = "drafts::IntensiveDraft"))]
        draft: Value,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        editing: Option<EditedRow>,
    },
    /// Hides or pins an assignment on the person's own lists.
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
        // Stored and synced, but no page shows it.
        #[cfg_attr(feature = "operations", schemars(skip))]
        completed_at: Option<String>,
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
    #[cfg_attr(feature = "operations", schemars(skip))]
    UndoClassDays { course_id: String },
    /// Records that the person checked the imported timetable.
    MarkTimetableReviewed,
    /// Opening an item of Today's recent list: it stops being new until it
    /// changes again.
    MarkRecentSeen { list: RecentKind, id: String },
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
    DismissAnnouncement { id: String },
}

#[cfg(feature = "ts")]
pub fn declarations(cfg: &ts_rs::Config) -> Vec<String> {
    vec![
        WorkspaceCommit::decl(cfg),
        WorkspaceIntent::decl(cfg),
        PlanEdit::decl(cfg),
        AdoptedDraft::decl(cfg),
        OfferingRef::decl(cfg),
        PlanHistoryState::decl(cfg),
        EditedRow::decl(cfg),
        WorkspaceChange::decl(cfg),
    ]
}

/// What intents that agent tools share read (`DataStore::agent_write`).
pub(crate) mod reads {
    use app_rules::workspace::changes::WorkspaceChange::{self, *};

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
            | Self::SetStudyProfile { .. }
            | Self::SelectTerm { .. }
            | Self::AddTerm { .. }
            | Self::RemoveTerm { .. }
            | Self::UndoPlanEdit { .. }
            | Self::RedoPlanEdit { .. }
            | Self::MarkTimetableReviewed
            | Self::DismissAnnouncement { .. }
            | Self::SetClassGroup { .. } => &[],
            Self::EditAcademicProfile { .. } => &[],
            Self::SaveCalendarException { .. } | Self::DeleteCalendarException { .. } => {
                &[Calendar]
            }
            Self::SetCourseOnTimetable { .. }
            | Self::SetTimetableNote { .. }
            | Self::RecordLesson { .. }
            | Self::RemoveLessonMark { .. }
            | Self::SetLessonMarks { .. } => &[Courses],
            Self::SaveCourse { .. } | Self::DeleteCourseBatch { .. } => &[Courses, Plans],
            Self::SaveIntensiveSchedule { .. } => &[Courses, Calendar],
            Self::EditPlan { .. } => reads::CATALOG_PLANS,
            Self::SaveEvent { .. } | Self::DeleteEvent { .. } | Self::CopyEvents { .. } => {
                reads::EVENTS
            }
            Self::SetSubscription { .. } => &[Subscriptions],
            Self::SetScheduledTaskEnabled { .. } => &[ScheduledTasks],
            Self::SetAssignmentMark { .. } => reads::ASSIGNMENT_MARKS,
            Self::MarkRecentSeen { .. } | Self::MarkAllRecentSeen => {
                &[Courses, Materials, Assignments]
            }
            // A session or exam is found on the dated agenda.
            Self::EditExam { .. }
            | Self::MarkSession { .. }
            | Self::SetClassRoom { .. }
            | Self::DecideSession { .. }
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
    /// The plan's edits, for Undo and Redo in the planner.
    plan: PlanHistory,
    /// The session the last `MarkSession` changed and its record before.
    session: Option<SessionMarkReceipt>,
    /// What the last `EditClassDays` changed and how it was before.
    class_days: Option<ClassDaysReceipt>,
}

#[derive(Clone)]
struct ClassDaysReceipt {
    course_id: String,
    /// The course's session records before and after the draft.
    done: occurrence::SessionWrite,
}

#[derive(Clone)]
struct SessionMarkReceipt {
    key: String,
    done: MarkUndo,
}

/// What undoing a mark puts back: an exam row's correction as it was, or a
/// class session's records (slotledger `ftq4h5`).
#[derive(Clone)]
enum MarkUndo {
    /// The record's own fields, without its storage identity; `None` when
    /// the exam had no record.
    Exam(Option<Value>),
    Session(Box<occurrence::SessionWrite>),
}

impl WorkspaceService {
    pub fn new(store: DataStore) -> Self {
        Self { store, undo: Arc::default() }
    }

    /// Applies `intent` and returns what it changed, for a shell that
    /// queries again what reads those changes.
    pub fn commit(&self, intent: WorkspaceIntent) -> Result<WorkspaceCommit, DataError> {
        // The receipt and database change are one operation. A second caller
        // can see the new database state before this call returns; keep it
        // from copying the preceding receipt or overwriting the new one.
        let mut receipt = self.undo.lock().unwrap_or_else(PoisonError::into_inner);
        let mut undo = receipt.clone();
        let reads = intent.reads();
        let stepping = matches!(
            intent,
            WorkspaceIntent::UndoPlanEdit { .. } | WorkspaceIntent::RedoPlanEdit { .. }
        );
        let planning = stepping || matches!(intent, WorkspaceIntent::EditPlan { .. });
        let ((), seq, tables) = self
            .store
            .workspace_write(
                store::WorkspaceChangeSource::UserIntent,
                reads,
                |write, current, school| apply_intent(write, current, school, intent, &mut undo),
            )
            .inspect_err(|error| {
                // A step that no longer matches the plan leaves none to go back to.
                if stepping && matches!(error, DataError::Conflict(_)) {
                    receipt.plan.forget();
                }
            })?;
        // Only a committed add or undo changes what Undo reverses.
        let plan_step = undo.plan.recorded_since(&receipt.plan);
        *receipt = undo;
        Ok(WorkspaceCommit {
            changes: workspace_changes::changes_for(&tables)
                .into_iter()
                .collect(),
            seq,
            plan_history: planning.then(|| receipt.plan.state()),
            plan_step,
        })
    }

    /// What Undo and Redo in the planner would act on now.
    pub fn plan_history(&self) -> PlanHistoryState {
        let receipt = self.undo.lock().unwrap_or_else(PoisonError::into_inner);
        receipt.plan.state()
    }
}

/// Applies an agent's `intent`, with access checked in its transaction, and
/// answers whether it changed anything. The app's Undo stays with the person's
/// own last change.
#[cfg(feature = "agent")]
pub(crate) fn commit_for_agent(
    store: &DataStore,
    intent: WorkspaceIntent,
) -> Result<bool, store::AgentWriteError> {
    let reads = intent.reads();
    store
        .agent_commit(reads, |write, current, school| {
            apply_intent(write, current, school, intent, &mut UndoReceipts::default())
        })
        .map(|((), changed)| changed)
}

/// Saves one weekly personal event in `term_id` and returns its id. Shared
/// by the `SaveEvent` intent and agent tools, so both meet one set of rules
/// (`app_rules::workspace::checks::validate_local_record`).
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
        let title = row.get("title").and_then(Value::as_str);
        let color = app_rules::workspace::colors::event_color(None, title.unwrap_or_default());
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
    school: &school_reads::SchoolReads,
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
                settings::apply_preferences(&mut settings, change.patch());
            }
            write.save_settings(&settings)
        }
        WorkspaceIntent::UpdateSettings { shown, edited } => {
            let mut settings = current
                .get("settings")
                .cloned()
                .unwrap_or_else(|| json!({}));
            if let Some(shown) = shown {
                settings::apply_form_edit(&mut settings, &shown, &edited, "settings")?;
            } else {
                if !edited.is_object() {
                    return Err("settings must be an object".into());
                }
                settings::apply_preferences(&mut settings, edited);
            }
            write.save_settings(&settings)
        }
        WorkspaceIntent::SetStudyProfile {
            admission_year,
            mut study_enrollments,
        } => {
            app_rules::workspace::study_profile::canonicalize_study_enrollments(
                &mut study_enrollments,
            )?;
            let mut profile = academic_profile_with_admission_year(current, admission_year)?;
            profile.insert("studyEnrollments".into(), serde_json::to_value(study_enrollments)?);
            write.save_setting("academicProfile", &Value::Object(profile))
        }
        WorkspaceIntent::EditAcademicProfile { shown, edited } => {
            let mut profile = current
                .get("academicProfile")
                .cloned()
                .unwrap_or_else(|| json!({}));
            settings::apply_form_edit(&mut profile, &shown, &edited, "academic profile")?;
            write.save_setting("academicProfile", &profile)
        }
        WorkspaceIntent::SelectTerm { term_id } => {
            validate_term(&term_id)?;
            write.save_setting("selectedTerm", &Value::String(term_id))
        }
        WorkspaceIntent::AddTerm { term_id } => edit_terms(write, current, term_id, true),
        WorkspaceIntent::RemoveTerm { term_id } => edit_terms(write, current, term_id, false),
        WorkspaceIntent::SaveCourse { draft, term_id, editing } => {
            save_course(write, current, draft, term_id, editing)
        }
        WorkspaceIntent::DeleteCourseBatch { courses } => {
            delete_course_batch(write, current, courses)
        }
        WorkspaceIntent::SetCourseOnTimetable { course_id, on_timetable } => {
            set_course_on_timetable(write, current, &course_id, on_timetable)
        }
        WorkspaceIntent::SetTimetableNote { course_id, note } => {
            set_timetable_note(write, current, &course_id, &note)
        }
        WorkspaceIntent::EditPlan { edit } => edit_plan(write, current, edit, &mut undo.plan),
        WorkspaceIntent::UndoPlanEdit { step } => step_plan(write, &mut undo.plan, true, step),
        WorkspaceIntent::RedoPlanEdit { step } => step_plan(write, &mut undo.plan, false, step),
        WorkspaceIntent::SaveEvent { draft, term_id, editing } => {
            save_event(write, current, &draft, &term_id, editing).map(|_| ())
        }
        WorkspaceIntent::DeleteEvent { event } => {
            edited_row(current, "events", &event)?;
            delete_event(write, current, &event.id)
        }
        WorkspaceIntent::CopyEvents { from_term_id, term_id } => {
            copy_events(write, current, &from_term_id, &term_id)
        }
        WorkspaceIntent::SaveCalendarException { draft, editing } => {
            save_calendar_exception(write, current, draft, editing)
        }
        WorkspaceIntent::DeleteCalendarException { exception } => {
            edited_row(current, "exceptions", &exception)?;
            write
                .delete("calendar_exceptions", &exception.id, None)
                .map(|_| ())
        }
        WorkspaceIntent::SetSubscription { subscription_kind, enabled } => {
            set_subscription(write, current, subscription_kind, enabled)
        }
        WorkspaceIntent::EditExam {
            exam_key,
            date,
            start_time,
            end_time,
            room,
            if_changed,
        } => {
            let correction = exams::ExamCorrection { date, start_time, end_time, room };
            if if_changed
                && !exams::correction_changes_exam(current, school, &exam_key, &correction)
            {
                return Ok(());
            }
            if !exams::is_exam_key(school, &exam_key) {
                let done = occurrence::session_write(
                    current,
                    school,
                    &exam_key,
                    occurrence::SessionChange::Exam(correction),
                )?;
                return save_session(write, current, &done);
            }
            let row = exams::corrected_exam_override(current, school, &exam_key, correction)?;
            save_exam_override(write, current, school, &exam_key, row)
        }
        WorkspaceIntent::MarkSession { key, mark } => {
            let done = if exams::is_exam_key(school, &key) {
                let before = session_record(current, school, &key)?;
                let row = exams::marked_session_override(current, school, &key, &mark)?;
                save_exam_override(write, current, school, &key, row)?;
                MarkUndo::Exam(before)
            } else {
                let done = occurrence::session_write(
                    current,
                    school,
                    &key,
                    occurrence::SessionChange::Mark(mark.parse()?),
                )?;
                save_session(write, current, &done)?;
                MarkUndo::Session(Box::new(done))
            };
            undo.session = Some(SessionMarkReceipt { key, done });
            Ok(())
        }
        WorkspaceIntent::SetClassRoom { key, room, scope, seen } => {
            let mut once = room.trim();
            if scope != RoomScope::Once {
                save_weekly_room(write, current, school, &key, once, scope)?;
                // The weekly room then shows on this class too.
                once = "";
            }
            let done = occurrence::session_write(
                current,
                school,
                &key,
                occurrence::SessionChange::Room { room: once.to_owned(), seen },
            )?;
            save_session(write, current, &done)
        }
        WorkspaceIntent::DecideSession { review, version, decision } => {
            let done = occurrence::review_write(current, school, &review, &version, decision)?;
            save_session(write, current, &done)
        }
        WorkspaceIntent::UndoMarkSession { key } => {
            let receipt = undo
                .session
                .take_if(|receipt| receipt.key == key)
                .ok_or_else(|| {
                    DataError::InvalidInput("nothing to undo for this session".into())
                })?;
            match receipt.done {
                MarkUndo::Exam(row) => save_exam_override(write, current, school, &key, row),
                MarkUndo::Session(done) => {
                    let back = occurrence::session_undo(current, &done)?;
                    save_session(write, current, &back)
                }
            }
        }
        WorkspaceIntent::LinkExam { exam_key, course_id } => {
            let row = exams::linked_exam_override(
                current,
                school,
                &exam_key,
                course_id.as_deref().filter(|id| !id.is_empty()),
            )?;
            save_exam_override(write, current, school, &exam_key, row)
        }
        WorkspaceIntent::RemoveExam { exam_key } => {
            if !exams::is_exam_key(school, &exam_key) {
                let done = occurrence::session_write(
                    current,
                    school,
                    &exam_key,
                    occurrence::SessionChange::Unmark,
                )?;
                return save_session(write, current, &done);
            }
            let row = exams::removed_exam_override(current, school, &exam_key)?;
            save_exam_override(write, current, school, &exam_key, row)
        }
        WorkspaceIntent::SetScheduledTaskEnabled { task_id, enabled } => {
            set_scheduled_task_enabled(write, current, &task_id, enabled)
        }
        WorkspaceIntent::SaveIntensiveSchedule { course_id, draft, editing } => {
            save_intensive(write, current, &course_id, draft, editing)
        }
        WorkspaceIntent::SetAssignmentMark {
            assignment_id,
            hidden,
            pinned,
            completed_at,
        } => set_assignment_mark(write, current, &assignment_id, hidden, pinned, completed_at),
        WorkspaceIntent::RecordLesson {
            course_id,
            occurrence,
            section_id,
        } => record_lesson(write, current, &course_id, occurrence, section_id),
        WorkspaceIntent::RemoveLessonMark { course_id, occurrence } => {
            remove_lesson_mark(write, current, &course_id, &occurrence)
        }
        WorkspaceIntent::SetLessonMarks { course_id, marks } => {
            set_lesson_marks(write, current, &course_id, marks)
        }
        WorkspaceIntent::EditClassDays { course_id, draft } => {
            let done = edit_class_days(write, current, school, &course_id, &draft)?;
            undo.class_days = Some(ClassDaysReceipt { course_id, done });
            Ok(())
        }
        WorkspaceIntent::UndoClassDays { course_id } => {
            let receipt = undo
                .class_days
                .take_if(|receipt| receipt.course_id == course_id)
                .ok_or_else(|| DataError::InvalidInput("nothing to undo for this course".into()))?;
            let back = occurrence::session_undo(current, &receipt.done)?;
            save_session(write, current, &back)
        }
        WorkspaceIntent::MarkTimetableReviewed => {
            let mut status = current
                .get("importStatus")
                .cloned()
                .unwrap_or_else(|| json!({}));
            object_mut(&mut status, "import status")?.insert(
                "timetableReviewedAt".into(),
                Value::String(clock::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
            );
            write.save_setting("importStatus", &status)
        }
        WorkspaceIntent::MarkRecentSeen { list, id } => {
            let version = today::recent_version(current, list, &id)
                .ok_or_else(|| DataError::from("recent item was not found"))?;
            save_recent_seen(write, current, [(today::recent_key(list, &id), version)])
        }
        WorkspaceIntent::DismissAnnouncement { id } => write.dismiss_announcement(&id),
        WorkspaceIntent::MarkAllRecentSeen => {
            let now = clock::now().fixed_offset();
            save_recent_seen(write, current, today::unseen_recent(current, now))
        }
        WorkspaceIntent::SetClassGroup { semester, group } => {
            app_rules::workspace::class_groups::validate_semester(&semester)?;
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

/// Records recent items as seen at the news they were shown for.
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
    let since = clock::now() - chrono::Duration::days(today::RECENT_DAYS);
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

/// The record that applies to a session, without its storage identity, as a
/// draft `save_exam_override` writes back. One an exam adopted keeps the key it
/// was stored under, so writing it back leaves it adopted as before.
fn session_record(
    current: &Value,
    school: &school_reads::SchoolReads,
    key: &str,
) -> Result<Option<Value>, DataError> {
    Ok(exams::effective_change(current, school, key)?
        .and_then(|stored| stored.row.as_object())
        .map(|row| {
            let mut draft = row.clone();
            for field in ["id", "rev", "updatedAt", "updatedBy", "deletedAt"] {
                draft.remove(field);
            }
            Value::Object(draft)
        }))
}

/// Stores what a session write changed (slotledger `ftq4h5`): each changed
/// record under its id at the revision read, with the units a choice of its
/// lesson decided written again; each new one under an id the store gives
/// it; and each record it took away as deleted.
pub(super) fn save_session(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    done: &occurrence::SessionWrite,
) -> Result<(), DataError> {
    let (put, delete) = done.writes()?;
    for (id, mut content) in put {
        let (rev, rewritten) = match &id {
            Some(id) => {
                content["id"] = id.clone().into();
                let rev = rows(current, "sessionRecords")?
                    .find(|row| row["id"].as_str() == Some(id.as_str()))
                    .and_then(|row| row["rev"].as_u64());
                (rev, done.rewritten(id))
            }
            None => (None, Default::default()),
        };
        write.put_rewriting("session_records", content, rev, &rewritten)?;
    }
    for id in delete {
        delete_visible(write, current, "sessionRecords", "session_records", &id)?;
    }
    Ok(())
}

/// One override per session key: write the new content, or remove the row
/// once nothing personal remains. A correction the exam adopted from its
/// renamed row moves to the exam's own key in the same record, which keeps
/// what a later version stored in it.
fn save_exam_override(
    write: &WorkspaceWrite<'_, '_>,
    current: &Value,
    school: &school_reads::SchoolReads,
    key: &str,
    row: Option<Value>,
) -> Result<(), DataError> {
    let existing = exams::effective_change(current, school, key)?.map(|stored| stored.row);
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
