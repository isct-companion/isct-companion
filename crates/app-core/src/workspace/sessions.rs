//! The person's changes to dated classes and exams.
use super::*;
use app_rules::error::RuleError;
use app_rules::schedule::class_room::{weekly_room, WeeklyRoom};
use app_rules::schedule::lesson_plan;
use app_rules::schedule::occurrence::{SessionChange, SessionWrite};
use app_rules::workspace::contracts::{ScheduleOverride, SessionRecord, SyncMeta};

/// The most class dates a course keeps added: a quarter's worth twice over.
const EXTRA_CLASSES: usize = 60;

impl WorkspaceEdit<'_> {
    pub(super) fn edit_exam(
        &self,
        key: &str,
        correction: ExamCorrection,
        if_changed: bool,
    ) -> Result<(), DataError> {
        let (before, school) = (self.before, self.school);
        if if_changed && !exams::correction_changes_exam(before, school, key, &correction) {
            return Ok(());
        }
        if !exams::is_exam_key(school, key) {
            return self.change_session(key, SessionChange::Exam(correction));
        }
        let change = exams::corrected_exam_override(before, school, key, correction)?;
        self.save_exam_override(key, change)
    }

    /// Marks a class or an exam, and returns what puts it back.
    pub(super) fn mark_session(&self, key: &str, mark: &str) -> Result<MarkUndo, DataError> {
        let (before, school) = (self.before, self.school);
        if exams::is_exam_key(school, key) {
            let stored = exams::effective_change(before, school, key);
            let change = exams::marked_session_override(before, school, key, mark.parse()?)?;
            self.save_exam_override(key, change)?;
            return Ok(MarkUndo::Exam(stored.map(|stored| Box::new(stored.change.clone()))));
        }
        let mark = SessionChange::Mark(mark.parse()?);
        let done = occurrence::session_write(before, school, key, mark)?;
        self.save_session(&done)?;
        Ok(MarkUndo::Session(Box::new(done)))
    }

    pub(super) fn undo_mark(&self, key: &str, done: MarkUndo) -> Result<(), DataError> {
        match done {
            MarkUndo::Exam(change) => self.save_exam_override(key, change.map(|change| *change)),
            MarkUndo::Session(done) => {
                let back = occurrence::session_undo(self.before, &done)?;
                self.save_session(&back)
            }
        }
    }

    pub(super) fn remove_exam(&self, key: &str) -> Result<(), DataError> {
        if !exams::is_exam_key(self.school, key) {
            return self.change_session(key, SessionChange::Unmark);
        }
        let change = exams::removed_exam_override(self.before, self.school, key)?;
        self.save_exam_override(key, change)
    }

    pub(super) fn set_class_room(
        &self,
        key: &str,
        room: &str,
        scope: RoomScope,
        seen: Option<String>,
    ) -> Result<(), DataError> {
        let mut once = room;
        if scope != RoomScope::Once {
            self.save_weekly_room(key, room, scope)?;
            // The weekly room then shows on this class too.
            once = "";
        }
        self.change_session(key, SessionChange::Room { room: once.to_owned(), seen })
    }

    /// Stores a room for every week of the class session `key` names.
    fn save_weekly_room(&self, key: &str, room: &str, scope: RoomScope) -> Result<(), DataError> {
        match weekly_room(self.before, &self.school.rooms, key, room, scope)? {
            WeeklyRoom::Own { course_id, meetings } => {
                let mut course = self.course(&course_id)?.clone();
                course.meetings = meetings;
                self.write.save(&course)?;
                Ok(())
            }
            WeeklyRoom::Overlay { course_id, rooms } => {
                self.edit_overlay(self.course(&course_id)?, |overlay| overlay.rooms = rooms)
            }
        }
    }

    fn change_session(&self, key: &str, change: SessionChange) -> Result<(), DataError> {
        let done = occurrence::session_write(self.before, self.school, key, change)?;
        self.save_session(&done)
    }

    /// Stores what a session write changed (slotledger `ftq4h5`): each changed
    /// record under its id at the revision read, with the units a choice of its
    /// lesson decided written again; each new one under an id the store gives
    /// it; and each record it took away as deleted.
    pub(super) fn save_session(&self, done: &SessionWrite) -> Result<(), DataError> {
        let stored = &self.before.session_records;
        let (put, delete) = done.writes()?;
        for (id, mut record) in put {
            let Some(id) = id else {
                self.write.save(&record)?;
                continue;
            };
            let rev = stored.iter().find(|row| row.meta.id == id);
            let rev = rev.map(|row| row.meta.rev);
            let rewritten = done.rewritten(&id);
            record.meta.id = id;
            self.write.save_rewriting(&record, rev, &rewritten)?;
        }
        for id in delete {
            let record = live(stored, &id).ok_or_else(|| not_found("sessionRecords"))?;
            self.write
                .delete::<SessionRecord>(&id, Some(record.meta.rev))?;
        }
        Ok(())
    }

    /// One override per session key: write the new content, or remove the row
    /// once nothing personal remains. A correction the exam adopted from its
    /// renamed row moves to the exam's own key in the same record, which keeps
    /// what a later version stored in it.
    pub(super) fn save_exam_override(
        &self,
        key: &str,
        change: Option<ScheduleChange>,
    ) -> Result<(), DataError> {
        let existing = exams::effective_change(self.before, self.school, key);
        let existing = existing.map(|stored| &stored.meta);
        match (change, existing) {
            (Some(change), existing) => {
                // Without an id the store reuses the key's deleted row, if any:
                // target keys are unique, tombstones included.
                let id = existing.map(|meta| meta.id.clone()).unwrap_or_default();
                let meta = SyncMeta { id, ..SyncMeta::default() };
                self.write.save(&ScheduleOverride { meta, change })?;
            }
            (None, Some(existing)) => {
                self.write
                    .delete::<ScheduleOverride>(&existing.id, Some(existing.rev))?;
            }
            (None, None) => {}
        }
        Ok(())
    }

    /// Saves the class-days editor's draft in one write (slotledger `3eb157`):
    /// the dates it adds and takes away and the marks it sets are the course's
    /// session records (`ftq4h5`). Returns what it wrote, for the undo.
    pub(super) fn edit_class_days(
        &self,
        course_id: &str,
        draft: &ClassDayDraft,
    ) -> Result<SessionWrite, DataError> {
        self.course(course_id)?;
        if !draft.add.is_empty() {
            self.check_added_days(course_id, draft)?;
        }
        let schedule = |error: RuleError| DataError::from(error.to_string());
        let done = occurrence::class_days_write(self.before, self.school, course_id, draft)
            .map_err(schedule)?;
        let records = done.after.records();
        let added = records.values().filter(|record| record.target.added);
        if added.count() > EXTRA_CLASSES {
            return Err(DataError::InvalidInput("too many added class dates".into()));
        }

        self.save_session(&done)?;
        Ok(done)
    }

    /// An added day is a day of the course's quarters without a class yet.
    fn check_added_days(&self, course_id: &str, draft: &ClassDayDraft) -> Result<(), DataError> {
        let schedule = |error: RuleError| DataError::from(error.to_string());
        let refused = |why: &str| Err(DataError::InvalidInput(why.into()));
        let span = lesson_plan::class_day_span(self.before, course_id).map_err(schedule)?;
        let classes = lesson_plan::course_classes(self.before, self.school, course_id);
        let classes = classes.map_err(schedule)?;
        for date in &draft.add {
            if chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").is_err() {
                return Err("class date must be YYYY-MM-DD".into());
            }
            if !span
                .as_ref()
                .is_some_and(|(from, to)| from <= date && date <= to)
            {
                return refused("the date is outside the course's quarters");
            }
            // A day already on the list is switched, not added again.
            let mut taken = classes.iter().filter(|class| class.status.takes_place());
            if taken.any(|class| &class.date == date) && !draft.remove.contains(date) {
                return refused("the course already has a class that day");
            }
        }
        Ok(())
    }
}
