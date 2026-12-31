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
mod events;
mod sessions;

use app_infra::clock;
use app_local::store::{self, workspace_changes, DataError, DataStore, WorkspaceWrite};
use app_rules::{
    schedule::{
        class_room::RoomScope,
        exams::{self, ExamCorrection},
        lesson_plan::{ClassDayDraft, LessonAnchor},
        occurrence::{self, SessionDecision},
        school_reads::SchoolReads,
    },
    views::{
        preferences::Preference,
        today::{self, RecentKind},
    },
    workspace::{
        changes::WorkspaceChange,
        class_groups::{validate_semester, ClassGroup},
        contracts::{CalendarException, ScheduleChange, Workspace},
        records::EditedRow,
        rows::{shell_json, Stored},
        settings,
        study_profile::{canonicalize_study_enrollments, StudyEnrollment},
    },
};
use catalog::CatalogAddReceipt;
use courses::validate_term;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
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
    /// Takes planned courses out of a term.
    RemoveCatalogPlans {
        course_ids: Vec<String>,
        term_id: String,
    },
    /// Shows a course on the timetable, or leaves it off.
    SetCourseOnTimetable {
        course_id: String,
        on_timetable: bool,
    },
    /// Plans catalog courses in every quarter they are taught in.
    AddCatalogCourses { offering_ids: Vec<String> },
    /// Takes back the courses the last `AddCatalogCourses` planned.
    #[cfg_attr(feature = "operations", schemars(skip))]
    UndoCatalogCourses { offering_ids: Vec<String> },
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
    /// Hides, pins or marks done an assignment on the person's own lists.
    /// `done` is for work the LMS never hears of; what the LMS says is handed
    /// in stays so.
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
        done: Option<bool>,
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
            | Self::UndoCatalogCourses { .. }
            | Self::MarkTimetableReviewed
            | Self::DismissAnnouncement { .. }
            | Self::SetClassGroup { .. } => &[],
            Self::EditAcademicProfile { .. } => &[],
            Self::SaveCalendarException { .. } | Self::DeleteCalendarException { .. } => {
                &[Calendar]
            }
            Self::SetCourseOnTimetable { .. }
            | Self::RecordLesson { .. }
            | Self::RemoveLessonMark { .. }
            | Self::SetLessonMarks { .. } => &[Courses],
            Self::SaveCourse { .. }
            | Self::DeleteCourseBatch { .. }
            | Self::RemoveCatalogPlans { .. } => &[Courses, Plans],
            Self::SaveIntensiveSchedule { .. } => &[Courses, Calendar],
            Self::AddCatalogCourses { .. } => reads::CATALOG_PLANS,
            Self::SaveEvent { .. } | Self::DeleteEvent { .. } | Self::CopyEvents { .. } => {
                reads::EVENTS
            }
            Self::SetSubscription { .. } => &[Subscriptions],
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
    /// What the exam's record said, `None` when it had none.
    Exam(Option<Box<ScheduleChange>>),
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
        let ((), seq, tables) = self.store.workspace_write(
            store::WorkspaceChangeSource::UserIntent,
            reads,
            |write, before, school| {
                WorkspaceEdit { write, before, school }.apply(intent, &mut undo)
            },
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
        .agent_commit(reads, |write, before, school| {
            let edit = WorkspaceEdit { write, before, school };
            edit.apply(intent, &mut UndoReceipts::default())
        })
        .map(|((), changed)| changed)
}

/// One change of the person's: the transaction it writes in, and what was read
/// under its lock before it. Its operations stand with their subjects:
/// `courses`, `catalog`, `events`, `calendar` and `sessions`.
pub(crate) struct WorkspaceEdit<'a> {
    pub write: &'a WorkspaceWrite<'a, 'a>,
    pub before: &'a Workspace,
    pub school: &'a SchoolReads,
}

impl WorkspaceEdit<'_> {
    fn apply(&self, intent: WorkspaceIntent, undo: &mut UndoReceipts) -> Result<(), DataError> {
        use WorkspaceIntent as Intent;
        match intent {
            Intent::SetPreferences { changes } => self.set_preferences(changes),
            Intent::UpdateSettings { shown, edited } => self.update_settings(shown, edited),
            Intent::SetStudyProfile {
                admission_year,
                study_enrollments,
            } => self.set_study_profile(admission_year, study_enrollments),
            Intent::EditAcademicProfile { shown, edited } => {
                let mut profile = self.write.stored_settings()?["academicProfile"].take();
                let current = shell_json(&self.before.academic_profile)?;
                let label = "academic profile";
                settings::apply_form_edit(&mut profile, &current, &shown, &edited, label)?;
                self.write.save_setting("academicProfile", &profile)
            }
            Intent::SelectTerm { term_id } => {
                validate_term(&term_id)?;
                self.write
                    .save_setting("selectedTerm", &Value::String(term_id))
            }
            Intent::AddTerm { term_id } => self.add_term(term_id),
            Intent::RemoveTerm { term_id } => self.remove_term(&term_id),
            Intent::SaveCourse { draft, term_id, editing } => {
                self.save_course(&draft, term_id, editing.as_ref())
            }
            Intent::DeleteCourseBatch { courses } => self.delete_courses(&courses),
            Intent::RemoveCatalogPlans { course_ids, term_id } => {
                self.remove_course_plans_from_term(&course_ids, &term_id)
            }
            Intent::SetCourseOnTimetable { course_id, on_timetable } => {
                self.set_course_on_timetable(&course_id, on_timetable)
            }
            Intent::AddCatalogCourses { offering_ids } => {
                undo.catalog = Some(self.add_catalog_courses(offering_ids)?);
                Ok(())
            }
            Intent::UndoCatalogCourses { offering_ids } => {
                self.undo_catalog_courses(offering_ids, undo.catalog.take())
            }
            Intent::SaveEvent { draft, term_id, editing } => {
                self.save_event_form(&draft, term_id, editing.as_ref())
            }
            Intent::DeleteEvent { event } => {
                edited_row(&self.before.events, "events", &event)?;
                self.delete_event(&event.id)
            }
            Intent::CopyEvents { from_term_id, term_id } => {
                self.copy_events(&from_term_id, &term_id)
            }
            Intent::SaveCalendarException { draft, editing } => {
                self.save_calendar_exception(draft, editing.as_ref())
            }
            Intent::DeleteCalendarException { exception } => {
                edited_row(&self.before.exceptions, "exceptions", &exception)?;
                self.write
                    .delete::<CalendarException>(&exception.id, None)?;
                Ok(())
            }
            Intent::SetSubscription { subscription_kind, enabled } => {
                self.set_subscription(&subscription_kind, enabled)
            }
            Intent::EditExam {
                exam_key,
                date,
                start_time,
                end_time,
                room,
                if_changed,
            } => {
                let correction = ExamCorrection { date, start_time, end_time, room };
                self.edit_exam(&exam_key, correction, if_changed)
            }
            Intent::MarkSession { key, mark } => {
                let done = self.mark_session(&key, &mark)?;
                undo.session = Some(SessionMarkReceipt { key, done });
                Ok(())
            }
            Intent::SetClassRoom { key, room, scope, seen } => {
                self.set_class_room(&key, room.trim(), scope, seen)
            }
            Intent::DecideSession { review, version, decision } => {
                let (before, school) = (self.before, self.school);
                let done = occurrence::review_write(before, school, &review, &version, decision)?;
                self.save_session(&done)
            }
            Intent::UndoMarkSession { key } => {
                let receipt = undo.session.take_if(|receipt| receipt.key == key);
                let receipt = receipt.ok_or_else(|| {
                    DataError::InvalidInput("nothing to undo for this session".into())
                })?;
                self.undo_mark(&key, receipt.done)
            }
            Intent::LinkExam { exam_key, course_id } => {
                let course_id = course_id.as_deref().filter(|id| !id.is_empty());
                let (before, school) = (self.before, self.school);
                let change = exams::linked_exam_override(before, school, &exam_key, course_id)?;
                self.save_exam_override(&exam_key, change)
            }
            Intent::RemoveExam { exam_key } => self.remove_exam(&exam_key),
            Intent::SaveIntensiveSchedule { course_id, draft, editing } => {
                self.save_intensive(&course_id, draft, editing.as_ref())
            }
            Intent::SetAssignmentMark {
                assignment_id,
                hidden,
                pinned,
                done,
            } => self.set_assignment_mark(&assignment_id, hidden, pinned, done),
            Intent::RecordLesson {
                course_id,
                occurrence,
                section_id,
            } => self.record_lesson(&course_id, occurrence, section_id),
            Intent::RemoveLessonMark { course_id, occurrence } => {
                self.remove_lesson_mark(&course_id, &occurrence)
            }
            Intent::SetLessonMarks { course_id, marks } => self.set_lesson_marks(&course_id, marks),
            Intent::EditClassDays { course_id, draft } => {
                let done = self.edit_class_days(&course_id, &draft)?;
                undo.class_days = Some(ClassDaysReceipt { course_id, done });
                Ok(())
            }
            Intent::UndoClassDays { course_id } => {
                let receipt = undo
                    .class_days
                    .take_if(|receipt| receipt.course_id == course_id);
                let receipt = receipt.ok_or_else(|| {
                    DataError::InvalidInput("nothing to undo for this course".into())
                })?;
                let back = occurrence::session_undo(self.before, &receipt.done)?;
                self.save_session(&back)
            }
            Intent::MarkTimetableReviewed => {
                let mut status = self.write.stored_settings()?["importStatus"].take();
                object_mut(&mut status, "import status")?
                    .insert("timetableReviewedAt".into(), Value::String(now_iso()));
                self.write.save_setting("importStatus", &status)
            }
            Intent::MarkRecentSeen { list, id } => {
                let version = today::recent_version(self.before, list, &id)
                    .ok_or_else(|| DataError::from("recent item was not found"))?;
                self.save_recent_seen([(today::recent_key(list, &id), version)])
            }
            Intent::DismissAnnouncement { id } => self.write.dismiss_announcement(&id),
            Intent::MarkAllRecentSeen => {
                let now = clock::now().fixed_offset();
                self.save_recent_seen(today::unseen_recent(self.before, now))
            }
            Intent::SetClassGroup { semester, group } => self.set_class_group(semester, group),
        }
    }

    fn set_preferences(&self, changes: Vec<Preference>) -> Result<(), DataError> {
        let mut settings = self.write.stored_settings()?["settings"].take();
        for change in changes {
            settings::apply_preferences(&mut settings, change.patch());
        }
        self.write.save_settings(&settings)
    }

    fn update_settings(&self, shown: Option<Value>, edited: Value) -> Result<(), DataError> {
        let mut settings = self.write.stored_settings()?["settings"].take();
        if let Some(shown) = shown {
            let current = shell_json(&self.before.settings)?;
            settings::apply_form_edit(&mut settings, &current, &shown, &edited, "settings")?;
        } else {
            if !edited.is_object() {
                return Err("settings must be an object".into());
            }
            settings::apply_preferences(&mut settings, edited);
        }
        self.write.save_settings(&settings)
    }

    fn set_study_profile(
        &self,
        admission_year: Option<i32>,
        mut study_enrollments: Vec<StudyEnrollment>,
    ) -> Result<(), DataError> {
        canonicalize_study_enrollments(&mut study_enrollments)?;
        let mut stored = self.write.stored_settings()?["academicProfile"].take();
        let profile = object_mut(&mut stored, "academic profile")?;
        match admission_year {
            Some(year) => profile.insert("admissionYear".into(), year.into()),
            None => profile.remove("admissionYear"),
        };
        profile.insert("studyEnrollments".into(), serde_json::to_value(study_enrollments)?);
        self.write.save_setting("academicProfile", &stored)
    }

    fn set_class_group(
        &self,
        semester: String,
        group: Option<ClassGroup>,
    ) -> Result<(), DataError> {
        validate_semester(&semester)?;
        let mut stored = self.write.stored_settings()?["classGroups"].take();
        if stored.is_null() {
            stored = json!({});
        }
        let groups = object_mut(&mut stored, "class groups")?;
        match group {
            Some(group) => groups.insert(semester, serde_json::to_value(group)?),
            None => groups.remove(&semester),
        };
        self.write.save_setting("classGroups", &stored)
    }

    /// Records recent items as seen at the news they were shown for.
    fn save_recent_seen(
        &self,
        seen_now: impl IntoIterator<Item = (String, String)>,
    ) -> Result<(), DataError> {
        // Only items still within the recent window can show again, so
        // older entries are dropped instead of kept forever.
        let since = clock::now() - chrono::Duration::days(today::RECENT_DAYS);
        let recent =
            |at: &str| chrono::DateTime::parse_from_rfc3339(at).is_ok_and(|at| at >= since);
        let mut seen = self.before.recent_seen.clone().unwrap_or_default();
        seen.retain(|_, at| recent(at));
        seen.extend(seen_now);
        self.write
            .save_setting("recentSeen", &serde_json::to_value(seen)?)
    }
}

/// The row a form edits, still live. A target deleted since the form opened
/// is a conflict, not a row to bring back. `field` is the list's name in the
/// workspace.
fn edited_row<'a, T: Stored>(
    rows: &'a [T],
    field: &str,
    editing: &EditedRow,
) -> Result<&'a T, DataError> {
    live(rows, &editing.id)
        .filter(|row| row.meta().edit_version.as_ref() == Some(&editing.version))
        .ok_or_else(|| DataError::conflict(format!("{field}/{} changed elsewhere", editing.id)))
}

/// The id a form's record is saved under: a new one, or that of the row it
/// edits, checked at the version the form was opened on.
fn id_for<T: Stored>(
    rows: &[T],
    field: &str,
    editing: Option<&EditedRow>,
) -> Result<String, DataError> {
    match editing {
        Some(editing) => Ok(edited_row(rows, field, editing)?.meta().id.clone()),
        None => Ok(Uuid::now_v7().to_string()),
    }
}

/// The row `id` unless it is deleted. One the school no longer lists counts.
fn live<'a, T: Stored>(rows: &'a [T], id: &str) -> Option<&'a T> {
    rows.iter()
        .find(|row| row.meta().id == id && !row.is_deleted())
}

fn not_found(field: &str) -> DataError {
    format!("{field} record was not found").into()
}

/// The current instant as records store it.
fn now_iso() -> String {
    clock::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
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
