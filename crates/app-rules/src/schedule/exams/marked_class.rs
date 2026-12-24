//! A class session the person marked as an exam or a quiz, as a view.
use super::view::{ExamSchedule, ExamView};
use crate::rooms::Rooms;
use crate::schedule::calendar::quarter_range;
use crate::schedule::course_scope::placement_terms;
use crate::schedule::occurrence::{key_date, CourseSessions, OccurrenceKind};
use crate::school::syllabus::course_code_key;
use crate::workspace::contracts::ScheduleChange;
use crate::workspace::rows;
use serde_json::Value;

/// Class sessions marked as exams or quizzes use the same source and
/// correction as the agenda, without laying out a day of unrelated sessions.
/// A marked session is listed only when the agenda of its day shows it as an
/// exam (slotledger `kgtded`): one that gives way to a timetable row of its
/// course, or whose slot another state decides, is not; the mark stays and
/// returns when the slot is its again.
pub(super) fn session_exam_views(
    workspace: &Value,
    rooms: &Rooms,
    term: &str,
    published: &[ExamView],
) -> Vec<ExamView> {
    let Ok(sessions) = CourseSessions::new(workspace, rooms, term) else {
        return Vec::new();
    };
    rows::all::<ScheduleChange>(workspace)
        .filter(ScheduleChange::names_session)
        .filter_map(|change| session_exam_view(&sessions, term, &change))
        .filter(|view| {
            sessions
                .blocks_on(&view.date, published, false)
                .is_ok_and(|blocks| {
                    blocks
                        .iter()
                        .any(|block| block.key == view.key && block.kind == OccurrenceKind::Exam)
                })
        })
        .collect()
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
