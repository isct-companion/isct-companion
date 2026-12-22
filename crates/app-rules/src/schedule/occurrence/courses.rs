//! The courses on a term's timetable, and the block a course's record makes of
//! one meeting.
use super::contracts::{Occurrence, OccurrenceKind};
use super::times::meeting_clock;
use crate::rooms::{RoomText, Rooms};
use crate::schedule::course_scope::placements;
use crate::workspace::contracts::{Course, Meeting};
use crate::workspace::courses::read;
use crate::workspace::periods::{teaching_periods, TeachingPeriod};
use crate::workspace::records::{array, text, visible};
use serde_json::Value;
use std::collections::HashSet;

/// A course's meetings without those another covers. Imported summaries can
/// contain both a full meeting and a contained slot (5–8 plus 7–8), and one
/// course cannot clash with its own duplicate. The school's rooms tell
/// duplicates, so a room the person sets on one does not bring the other back.
pub(crate) fn covering_meetings(meetings: Vec<Meeting>, clock: &[TeachingPeriod]) -> Vec<Meeting> {
    let covers = |a: &Meeting, b: &Meeting| {
        a.days == b.days
            && a.school_room() == b.school_room()
            && a.term_ids == b.term_ids
            && meeting_clock(a, clock)
                .ok()
                .zip(meeting_clock(b, clock).ok())
                .is_some_and(|((start_a, end_a), (start_b, end_b))| {
                    start_a <= start_b && end_a >= end_b
                })
    };
    let mut kept = Vec::<Meeting>::new();
    for meeting in meetings {
        if kept.iter().any(|existing| covers(existing, &meeting)) {
            continue;
        }
        kept.retain(|existing| !covers(&meeting, existing));
        kept.push(meeting);
    }
    kept
}

/// Courses on the timetable of `term`: those with a live membership or plan
/// item there. A course running 3Q–4Q is one course (its `termId` is where it
/// was added) with a row in each quarter.
pub fn scheduled_courses(workspace: &Value, term: &str) -> Vec<Course> {
    let clock = teaching_periods(workspace).unwrap_or_default();
    let ids: HashSet<&str> = placements(workspace)
        .filter(|row| text(row, "termId") == Some(term))
        .filter_map(|row| text(row, "courseId"))
        .collect();
    array(workspace, "courses")
        .iter()
        .filter(|row| visible(row) && text(row, "id").is_some_and(|id| ids.contains(id)))
        .filter_map(read)
        .map(|mut course| {
            course.meetings.retain(|meeting| {
                let terms = meeting.term_ids.as_ref();
                terms.is_none_or(|terms| terms.iter().any(|t| t == term))
            });
            course.meetings = covering_meetings(course.meetings, &clock);
            course
        })
        .collect()
}

/// The block of `course` meeting on `date` as `meeting` says. None when the
/// meeting's times cannot be read; `schedule_problems` reports that record.
pub(super) fn meeting_occurrence(
    course: &Course,
    meeting: &Meeting,
    key: String,
    date: &str,
    rooms: &Rooms,
    periods: &[TeachingPeriod],
) -> Option<Occurrence> {
    let clock = meeting_clock(meeting, periods).ok()?;
    let room = course.room(rooms, &meeting.room);
    Some(course_occurrence(course, key, date, room, clock))
}

/// The block of `course` on `date`, from what its record says of every
/// session.
pub(super) fn course_occurrence(
    course: &Course,
    key: String,
    date: &str,
    room: RoomText,
    (start, end): (String, String),
) -> Occurrence {
    let id = &course.meta.id;
    Occurrence {
        key,
        id: id.into(),
        kind: OccurrenceKind::Course,
        term_id: None,
        course_id: Some(id.into()),
        date: date.into(),
        title: course.title.clone(),
        subtitle: Some(course.code.clone()),
        room: room.raw,
        room_label: room.label,
        room_place: room.place,
        start_time: start,
        end_time: end,
        end_date: None,
        color: course.color.clone(),
        conflict: None,
        dim: Some(false),
        cancelled: None,
        periods: None,
        conflict_with: None,
        overridden: None,
        alternation: None,
        planned: None,
        quiz: None,
        source_changed: None,
        usual_room: None,
        grid: None,
        room_editable: None,
        mark: None,
    }
}
