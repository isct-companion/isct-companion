//! An exam as the lists show it, from what the resolver made of it.
use super::view::{ExamSchedule, ExamView};
use crate::error::RuleError;
use crate::rooms::Rooms;
use crate::schedule::occurrence::{CourseSessions, Occurrence, OccurrenceKind, ResolvedExam};
use crate::school::syllabus::course_code_key;
use crate::workspace::periods::canonical_clock;

/// The term's exams, each in the state its session has. The published facts
/// stay beside it (`ExamView::source`).
pub(super) fn resolved_views(sessions: &CourseSessions<'_>) -> Result<Vec<ExamView>, RuleError> {
    let views = sessions.exams()?.into_iter().map(|exam| match exam {
        ResolvedExam::Published(row, Some(block)) => Ok(published_view(row, block, sessions.rooms)),
        ResolvedExam::Published(row, None) => Ok(row.clone()),
        ResolvedExam::Marked(block) => {
            let original = sessions.original(&block.key)?;
            Ok(marked_view(&sessions.term, block, original, sessions.rooms))
        }
    });
    views.collect()
}

/// A row of the exam timetable as its session `block` has it: the row's own
/// values, or those the person gave the class under it.
fn published_view(row: &ExamView, block: Occurrence, rooms: &Rooms) -> ExamView {
    let mut view = row.clone();
    let clock = |time: &Option<String>| time.as_deref().and_then(canonical_clock);
    let timed = clock(&row.start_time).as_ref() == Some(&block.start_time)
        && clock(&row.end_time).as_ref() == Some(&block.end_time);
    if !timed {
        view.periods = None;
        view.start_time = Some(block.start_time);
        view.end_time = Some(block.end_time);
    }
    if !timed || block.date != row.date || block.room != row.room {
        // The class's review settles these values, not the exam's form.
        view.conflict = None;
    }
    let titled = block.title != row.title || row.edited && !row.differs_from_source(rooms);
    view.date = block.date;
    view.room = block.room;
    view.room_label = block.room_label;
    view.room_place = block.room_place;
    view.title = block.title;
    view.edited = titled || view.differs_from_source(rooms);
    let state = match (block.cancelled, block.kind, block.quiz) {
        (Some(true), ..) => "cancelled",
        (_, OccurrenceKind::Course, _) => "class",
        (.., Some(true)) => "quiz",
        _ => "exam",
    };
    let published = if row.status == "scheduled" {
        row.kind.as_str()
    } else {
        "cancelled"
    };
    if state != published {
        view.mark = Some(state.into());
        view.set_state(state);
    }
    view
}

/// A marked session's block as an exam view, against the class it was.
fn marked_view(
    term: &str,
    block: Occurrence,
    original: Option<Occurrence>,
    rooms: &Rooms,
) -> ExamView {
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
        || !rooms.table().same(&block.room, &source.room);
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
