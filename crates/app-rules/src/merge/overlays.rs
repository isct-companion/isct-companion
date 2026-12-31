//! The person's edits over the school's records: which of several rows for one
//! target stands, and what a course or an assignment shows with it.
use crate::workspace::contracts::{
    Assignment, AssignmentMark, Course, CourseOverride, CourseOverrides, SyncMeta,
};
use crate::workspace::course_ids::subject_of;
use crate::workspace::rows::Stored;
use chrono::DateTime;
use std::cmp::Ordering;
use std::collections::BTreeMap;

/// A person's edit of a school record.
pub(crate) trait Overlay: Stored {
    /// What names the record: its source key, and its id where one was known.
    fn target(&self) -> (&str, Option<&str>);
}

impl Overlay for CourseOverride {
    fn target(&self) -> (&str, Option<&str>) {
        (&self.source_key, self.course_id.as_deref())
    }
}

impl Overlay for AssignmentMark {
    fn target(&self) -> (&str, Option<&str>) {
        (&self.source_key, self.assignment_id.as_deref())
    }
}

/// The winning personal row for the course or assignment `id`, including a
/// deletion.
pub(crate) fn effective_overlay<'a, T: Overlay>(
    rows: &'a [T],
    id: &str,
    source_key: Option<&str>,
) -> Option<&'a T> {
    let source_key = source_key.unwrap_or(id);
    let names_it = |row: &&T| {
        let (key, target) = row.target();
        key == source_key || target == Some(id)
    };
    rows.iter()
        .filter(names_it)
        .max_by(|a, b| compare_rows(a.meta(), b.meta()))
}

/// A course can inherit the newest live colour from another offering of its
/// subject. Choose each offering's effective row before looking at its colour.
pub(crate) fn subject_color<'a>(rows: &'a [CourseOverride], id: &str) -> Option<&'a str> {
    let subject = subject_of(id)?;
    let mut winners = BTreeMap::<&str, &CourseOverride>::new();
    for row in rows {
        let Some(other) = row.course_id.as_deref() else {
            continue;
        };
        if other == id || subject_of(other) != Some(subject) {
            continue;
        }
        let winner = winners.entry(other).or_insert(row);
        if compare_rows(&row.meta, &winner.meta).is_gt() {
            *winner = row;
        }
    }
    winners
        .into_values()
        .filter(|row| !row.is_deleted() && row.color.is_some())
        .max_by(|a, b| compare_rows(&a.meta, &b.meta))
        .and_then(|row| row.color.as_deref())
}

/// Revisions belong to a single ID. Among independent IDs that already name
/// one target, keep the most recently edited live row, or the last deletion
/// when all are deleted. This also preserves what existing stores displayed.
fn compare_rows(a: &SyncMeta, b: &SyncMeta) -> Ordering {
    let written = |meta: &SyncMeta| DateTime::parse_from_rfc3339(&meta.updated_at).ok();
    let live = |meta: &SyncMeta| meta.deleted_at.is_none();
    live(a)
        .cmp(&live(b))
        .then_with(|| written(a).cmp(&written(b)))
        .then_with(|| a.id.cmp(&b.id))
}

/// Puts the person's marks on the assignments they are of.
pub fn mark_assignments(assignments: &mut [Assignment], marks: &[AssignmentMark]) {
    for assignment in assignments {
        let source_key = assignment.source_key.as_deref();
        let mark = effective_overlay(marks, &assignment.meta.id, source_key);
        let Some(mark) = mark.filter(|mark| !mark.is_deleted()) else {
            continue;
        };
        assignment.hidden = mark.hidden.then_some(true);
        assignment.pinned = Some(mark.pinned.unwrap_or(false));
        assignment.completed_at.clone_from(&mark.completed_at);
    }
}

/// Puts the person's edits of a course on it, with the colour another year's
/// offering of its subject has where it has none of its own.
pub fn edit_courses(courses: &mut [Course], overrides: &[CourseOverride]) {
    for course in courses {
        let overlay = effective_overlay(overrides, &course.meta.id, course.source_key.as_deref());
        if let Some(edit) = overlay.filter(|edit| !edit.is_deleted()) {
            course.overrides = Some(CourseOverrides {
                title: edit.title.clone(),
                instructor: edit.instructor.clone(),
                color: edit.color.clone(),
                lesson_log: edit.lesson_log.clone(),
                extra_classes: edit.extra_classes.clone(),
                rooms: edit.rooms.clone(),
            });
        }
        let own_color = course.overrides.as_ref();
        if own_color.is_none_or(|own| own.color.is_none()) {
            if let Some(color) = subject_color(overrides, &course.meta.id) {
                let shown = course.overrides.get_or_insert_default();
                shown.color = Some(color.to_owned());
            }
        }
        // The course editor writes a catalog or LMS course's effective
        // overlay, including its deletion or absence.
        if !course.is_own() {
            let missing = || Some("missing".to_owned());
            let version = overlay.map_or_else(missing, |edit| edit.meta.edit_version.clone());
            course.meta.edit_version = version;
            course.meta.rev = overlay.map_or(0, |edit| edit.meta.rev);
        }
    }
}
