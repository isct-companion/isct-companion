//! The person's own calendar dates, the published data they follow, the dates of
//! intensive courses, and their marks on assignments and lessons.
use super::*;
use app_rules::freshness::reference;
use app_rules::schedule::lesson_plan;
use app_rules::workspace::checks::read_draft;
use app_rules::workspace::contracts::{
    AssignmentMark, IntensiveSchedule, LessonMark, Subscription, SyncMeta,
};
use app_rules::workspace::records::string;

/// The most lesson marks a course keeps: two quarters of classes twice a
/// week, with room to spare; the oldest go first.
const LESSON_MARKS: usize = 60;

impl WorkspaceEdit<'_> {
    pub(super) fn save_calendar_exception(
        &self,
        draft: Value,
        editing: Option<&EditedRow>,
    ) -> Result<(), DataError> {
        let mut exception = exception_of_form(draft)?;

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
        draft: Value,
        editing: Option<&EditedRow>,
    ) -> Result<(), DataError> {
        self.course(course_id)?;
        // One schedule per course: a form opened on none must not add a second.
        let schedules = &self.before.intensive_schedules;
        let has_one = |row: &IntensiveSchedule| row.course_id == course_id && !row.is_deleted();
        if editing.is_none() && schedules.iter().any(has_one) {
            return Err(DataError::conflict("this course's intensive dates were set elsewhere"));
        }

        let mut draft = draft;
        let fields = object_mut(&mut draft, "record draft")?;
        fields.insert("id".into(), id_for(schedules, "intensiveSchedules", editing)?.into());
        fields.insert("courseId".into(), course_id.into());
        let schedule: IntensiveSchedule = read_draft("intensive_schedules", draft)?;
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

/// The exception the editor describes.
fn exception_of_form(mut draft: Value) -> Result<CalendarException, DataError> {
    let date = string(&draft, "date")?;
    chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map_err(|_| DataError::from("calendar exception date is invalid"))?;
    let label = string(&draft, "label")?.trim().to_owned();
    if label.is_empty() {
        return Err("calendar exception label is required".into());
    }
    let replacement = match string(&draft, "type")? {
        "replacement" => true,
        "no-class" | "holiday" | "break" => false,
        _ => return Err("calendar exception type is invalid".into()),
    };
    let day = draft["replacementDay"].as_u64();
    if replacement && !day.is_some_and(|day| (1..=7).contains(&day)) {
        return Err("replacement day must be within 1..7".into());
    }

    draft["label"] = label.into();
    if !replacement {
        draft["replacementDay"] = Value::Null;
    }
    Ok(read_draft("calendar_exceptions", draft)?)
}
