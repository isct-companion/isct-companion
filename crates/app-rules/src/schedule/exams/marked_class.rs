//! A class session the person marked as an exam or a quiz, as a view.
use super::view::{ExamSchedule, ExamView};
use crate::rooms::Rooms;
use crate::schedule::calendar::quarter_range;
use crate::schedule::course_scope::placement_terms;
use crate::schedule::occurrence::{key_date, CourseSessions, Occurrence, OccurrenceKind};
use crate::school::syllabus::course_code_key;
use crate::workspace::contracts::ScheduleChange;
use serde_json::Value;

/// The class sessions the person marked as exams or quizzes, as the agenda
/// of their days draws them (slotledger `kgtded`, `ftq4h5`): one that gives
/// way to a timetable row of its course, or whose slot another state
/// decides, is not listed; the mark stays and returns when the slot is its
/// again.
pub(super) fn session_exam_views(
    workspace: &Value,
    rooms: &Rooms,
    term: &str,
    published: &[ExamView],
) -> Vec<ExamView> {
    let Ok(sessions) = CourseSessions::new(workspace, rooms, term) else {
        return Vec::new();
    };
    let mut views = Vec::new();
    for date in sessions.marked_exam_days() {
        let Ok(blocks) = sessions.blocks_on(&date, published, false) else {
            continue;
        };
        for block in blocks {
            if block.kind != OccurrenceKind::Exam
                || published.iter().any(|exam| exam.key == block.key)
            {
                continue;
            }
            let original = sessions.original(&block.key).ok().flatten();
            views.push(marked_view(term, block, original));
        }
    }
    views
}

/// A marked session's block as an exam view, against the class it was.
fn marked_view(term: &str, block: Occurrence, original: Option<Occurrence>) -> ExamView {
    let class = original.as_ref().unwrap_or(&block);
    let source = ExamSchedule {
        date: class.date.clone(),
        start_time: Some(class.start_time.clone()),
        end_time: Some(class.end_time.clone()),
        room: class.room.clone(),
    };
    let edited = block.date != source.date
        || Some(&block.start_time) != source.start_time.as_ref()
        || Some(&block.end_time) != source.end_time.as_ref()
        || block.room != source.room;
    let mark = if block.quiz == Some(true) {
        "quiz"
    } else {
        "exam"
    };
    ExamView {
        id: block.key.clone(),
        key: block.key,
        kind: mark.into(),
        origin: "session".into(),
        term: term.into(),
        course_id: block.course_id,
        auto_linked: false,
        code: course_code_key(block.subtitle.as_deref().unwrap_or_default()),
        title: block.title,
        date: block.date,
        start_time: Some(block.start_time),
        end_time: Some(block.end_time),
        periods: None,
        room: block.room,
        room_label: block.room_label,
        room_place: block.room_place,
        notes: None,
        color: block.color,
        status: "scheduled".into(),
        source,
        edited,
        mark: Some(mark.into()),
        conflict: None,
    }
}

pub(super) fn session_exam_view(
    sessions: &CourseSessions<'_>,
    term: &str,
    change: &ScheduleChange,
) -> Option<ExamView> {
    let key = change.target_key.as_str();
    let mark = change
        .mark
        .as_deref()
        .filter(|mark| matches!(*mark, "exam" | "quiz"))?;
    let original = sessions.original(key).ok()??;
    let source = ExamSchedule {
        date: original.date.clone(),
        start_time: Some(original.start_time.clone()),
        end_time: Some(original.end_time.clone()),
        room: original.room.clone(),
    };
    let block = sessions.edited(original, change)?;
    if block.kind != OccurrenceKind::Exam {
        return None;
    }
    let edited = block.date != source.date
        || Some(&block.start_time) != source.start_time.as_ref()
        || Some(&block.end_time) != source.end_time.as_ref()
        || block.room != source.room;
    Some(ExamView {
        id: key.into(),
        key: key.into(),
        kind: mark.into(),
        origin: "session".into(),
        term: term.into(),
        course_id: block.course_id,
        auto_linked: false,
        code: course_code_key(block.subtitle.as_deref().unwrap_or_default()),
        title: block.title,
        date: block.date,
        start_time: Some(block.start_time),
        end_time: Some(block.end_time),
        periods: None,
        room: block.room,
        room_label: block.room_label,
        room_place: block.room_place,
        notes: None,
        color: block.color,
        status: "scheduled".into(),
        source,
        edited,
        mark: Some(mark.into()),
        conflict: None,
    })
}

/// The quarter a marked session belongs to: the one whose dates hold it.
/// A quarter ends before the next one starts, and one without known dates
/// schedules nothing.
pub(super) fn session_term(workspace: &Value, change: &ScheduleChange) -> Option<String> {
    let date = key_date(&change.target_key)?;
    placement_terms(workspace).into_iter().find(|term| {
        quarter_range(workspace, term)
            .ok()
            .flatten()
            .is_some_and(|range| range.contains(date))
    })
}
