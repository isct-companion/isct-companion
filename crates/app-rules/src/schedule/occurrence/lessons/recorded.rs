//! The lessons the person's records change, for readers that look past the
//! dates they read (the exam list, reminders, the years a range reaches).
use super::CourseSessions;
use crate::schedule::occurrence::contracts::SessionMark;
use crate::schedule::occurrence::sessions::key_date;
use crate::workspace::contracts::Workspace;
use crate::workspace::rows;
use std::collections::BTreeSet;

impl CourseSessions<'_> {
    /// The days a lesson the person marked as an exam or a quiz shows on:
    /// from their records, and from the old changes not yet converted.
    pub(crate) fn marked_exam_days(&self) -> BTreeSet<String> {
        let mut days = BTreeSet::new();
        for user in self.layers.values() {
            for (target, d) in &user.changes {
                let marked = d
                    .mark
                    .as_ref()
                    .is_some_and(|mark| matches!(mark.mine, SessionMark::Exam | SessionMark::Quiz));
                if !marked {
                    continue;
                }
                let exam_day = d
                    .exam
                    .as_ref()
                    .and_then(|e| e.mine.as_ref())
                    .and_then(|e| e.date);
                let moved = d.when.as_ref().map(|when| when.mine.date);
                days.insert(exam_day.or(moved).unwrap_or(target.slot.date).to_string());
            }
        }
        // An old change not yet converted may mark a lesson or move one a
        // record marks: every day it names is looked at.
        for (key, change) in &self.changes {
            days.extend(change.session_date().map(str::to_string));
            days.extend(key_date(key).map(str::to_string));
        }
        days
    }
}

/// A lesson the person's records change, as readers outside the agenda need
/// it: its course, the day it was published on, the day it shows on, and
/// whether the person gave it a room of its own.
pub(crate) struct RecordedLesson {
    pub course: String,
    pub from: chrono::NaiveDate,
    pub shown: chrono::NaiveDate,
    pub room: bool,
}

/// Every lesson the person's session records change.
pub(crate) fn recorded_lessons(workspace: &Workspace) -> Vec<RecordedLesson> {
    let layers = crate::schedule::session_diff::layers(rows::visible(&workspace.session_records));
    let mut lessons = Vec::new();
    for (course, user) in layers {
        for (target, d) in &user.changes {
            let exam_day = d
                .exam
                .as_ref()
                .and_then(|e| e.mine.as_ref())
                .and_then(|e| e.date);
            let moved = d.when.as_ref().map(|when| when.mine.date);
            lessons.push(RecordedLesson {
                course: course.clone(),
                from: target.slot.date,
                shown: exam_day.or(moved).unwrap_or(target.slot.date),
                room: d
                    .room
                    .as_ref()
                    .is_some_and(|room| room.mine.as_ref().is_some_and(|room| !room.is_empty())),
            });
        }
    }
    lessons
}
