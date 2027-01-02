//! The person's own calendar dates, the published data they follow, the dates of
//! intensive courses, and their marks on assignments and lessons.
use super::*;
use app_rules::freshness::reference;
use app_rules::schedule::lesson_plan;
use app_rules::workspace::contracts::{
    AssignmentMark, ExceptionType, IntensiveDay, IntensiveSchedule, LessonMark, Subscription,
    SyncMeta,
};
use drafts::{ExceptionKind, IntensiveDayDraft};

/// The most lesson marks a course keeps: two quarters of classes twice a
/// week, with room to spare; the oldest go first.
const LESSON_MARKS: usize = 60;

impl WorkspaceEdit<'_> {
    pub(super) fn save_calendar_exception(
        &self,
        draft: CalendarExceptionDraft,
        editing: Option<&EditedRow>,
    ) -> Result<(), DataError> {
        let mut exception = draft.into_exception()?;

        let edited = editing.map(|editing| &editing.id);
        let mut others = self
            .before
            .exceptions
            .iter()
            .filter(|other| !other.is_deleted());
        if others.any(|other| other.date == exception.date && Some(&other.meta.id) != edited) {
            return Err("that date already has a calendar exception".into());
        }

        exception.meta.id = id_for(&self.before.exceptions, "exceptions", editing)?;
        self.write.save(&exception)?;
        Ok(())
    }

    pub(super) fn set_subscription(&self, kind: &str, enabled: bool) -> Result<(), DataError> {
        if !reference::REFERENCE_KINDS.contains(&kind) {
            return Err("subscription kind is invalid".into());
        }
        let mut stored = self.before.subscriptions.iter();
        let stored = stored.find(|row| row.kind == kind && !row.is_deleted());
        let mut subscription = stored.cloned().unwrap_or_else(|| Subscription {
            meta: SyncMeta {
                id: format!("subscription:public:{kind}"),
                ..SyncMeta::default()
            },
            kind: kind.to_owned(),
            // Only 1.4.2 needs it (`contracts::Subscription`); stop writing
            // it once no 1.4.2 device syncs.
            url: reference::PUBLIC_INDEX.to_owned(),
            enabled,
        });
        subscription.enabled = enabled;
        self.write
            .save_read(&subscription, stored.map(|row| row.meta.rev))?;
        Ok(())
    }

    pub(super) fn save_intensive(
        &self,
        course_id: &str,
        draft: IntensiveDraft,
        editing: Option<&EditedRow>,
    ) -> Result<(), DataError> {
        self.course(course_id)?;
        // One schedule per course: a form opened on none must not add a second.
        let schedules = &self.before.intensive_schedules;
        let has_one = |row: &IntensiveSchedule| row.course_id == course_id && !row.is_deleted();
        if editing.is_none() && schedules.iter().any(has_one) {
            return Err(DataError::conflict("this course's intensive dates were set elsewhere"));
        }

        let mut schedule = draft.into_schedule(course_id);
        schedule.meta.id = id_for(schedules, "intensiveSchedules", editing)?;
        self.write.save(&schedule)?;
        Ok(())
    }

    /// Hides, pins or marks done one assignment, keeping what is not given.
    pub(super) fn set_assignment_mark(
        &self,
        assignment_id: &str,
        hidden: Option<bool>,
        pinned: Option<bool>,
        done: Option<bool>,
    ) -> Result<(), DataError> {
        let assignment = live(&self.before.assignments, assignment_id);
        let assignment = assignment.ok_or("assignment was not found")?;
        let source_key = assignment.source_key.as_deref();
        let completed_at = match done {
            Some(false) => None,
            Some(true) => assignment.completed_at.clone().or_else(|| Some(now_iso())),
            None => assignment.completed_at.clone(),
        };
        self.write.save(&AssignmentMark {
            // The store names it by its source key.
            meta: SyncMeta::default(),
            source_key: source_key.unwrap_or(assignment_id).to_owned(),
            assignment_id: Some(assignment_id.to_owned()),
            hidden: hidden.or(assignment.hidden).unwrap_or(false),
            pinned: Some(pinned.or(assignment.pinned).unwrap_or(false)),
            completed_at,
        })?;
        Ok(())
    }

    pub(super) fn record_lesson(
        &self,
        course_id: &str,
        occurrence: String,
        section_id: u64,
    ) -> Result<(), DataError> {
        let mut marks = lesson_plan::stored_marks(self.course(course_id)?);
        marks.retain(|mark| !lesson_plan::same_class(&mark.occurrence, &occurrence));
        marks.push(LessonAnchor { occurrence, section_id });
        self.set_lesson_marks(course_id, marks)
    }

    pub(super) fn remove_lesson_mark(
        &self,
        course_id: &str,
        occurrence: &str,
    ) -> Result<(), DataError> {
        let mut marks = lesson_plan::stored_marks(self.course(course_id)?);
        marks.retain(|mark| !lesson_plan::same_class(&mark.occurrence, occurrence));
        self.set_lesson_marks(course_id, marks)
    }

    pub(super) fn set_lesson_marks(
        &self,
        course_id: &str,
        mut marks: Vec<LessonAnchor>,
    ) -> Result<(), DataError> {
        let timed =
            |mark: &LessonAnchor| chrono::DateTime::parse_from_rfc3339(&mark.occurrence).is_ok();
        if !marks.iter().all(timed) {
            return Err("lesson occurrence must be RFC 3339".into());
        }
        let course = self.course(course_id)?;
        if marks.len() > LESSON_MARKS {
            marks.drain(..marks.len() - LESSON_MARKS);
        }
        let log = marks
            .into_iter()
            .map(|LessonAnchor { occurrence, section_id }| LessonMark { occurrence, section_id });
        let log = log.collect();
        self.edit_overlay(course, |overlay| overlay.lesson_log = Some(log))
    }
}

impl CalendarExceptionDraft {
    fn into_exception(self) -> Result<CalendarException, DataError> {
        chrono::NaiveDate::parse_from_str(&self.date, "%Y-%m-%d")
            .map_err(|_| DataError::from("calendar exception date is invalid"))?;
        let label = self.label.trim();
        if label.is_empty() {
            return Err("calendar exception label is required".into());
        }
        let replacement_day = match self.kind {
            ExceptionKind::Replacement => {
                let day = self.replacement_day.filter(|day| (1..=7).contains(day));
                Some(day.ok_or("replacement day must be within 1..7")?)
            }
            ExceptionKind::NoClass | ExceptionKind::Holiday | ExceptionKind::Break => None,
        };

        Ok(CalendarException {
            meta: SyncMeta::default(),
            label: label.to_owned(),
            date: self.date,
            exception_type: ExceptionType::from(self.kind).into(),
            replacement_day,
        })
    }
}

impl From<ExceptionKind> for ExceptionType {
    fn from(kind: ExceptionKind) -> Self {
        match kind {
            ExceptionKind::NoClass => Self::NoClass,
            ExceptionKind::Holiday => Self::Holiday,
            ExceptionKind::Break => Self::Break,
            ExceptionKind::Replacement => Self::Replacement,
        }
    }
}

impl IntensiveDraft {
    fn into_schedule(self, course_id: &str) -> IntensiveSchedule {
        let day = |IntensiveDayDraft { date, periods }| IntensiveDay {
            date,
            periods: periods.map(<(u8, u8)>::from),
        };
        IntensiveSchedule {
            meta: SyncMeta::default(),
            course_id: course_id.to_owned(),
            from: self.from,
            to: self.to,
            periods: self.periods.into(),
            days: Some(self.days.into_iter().map(day).collect()),
            room: self.room,
        }
    }
}
