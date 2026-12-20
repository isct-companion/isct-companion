//! What a stored correction says: the fields it changes on a view, and the
//! published facts it was made against (its `base`), written and read back.
use super::published::{clock, period_range};
use super::view::{ExamConflict, ExamSchedule, ExamView};
use crate::rooms::Rooms;
use crate::schedule::course_scope::term_courses;
use crate::workspace::colors::display_color;
use crate::workspace::periods::{canonical_clock, teaching_periods, TeachingPeriod};
use crate::workspace::records::text;
use serde_json::{json, Value};

/// A corrected exam as the published facts its correction recorded read, with
/// the correction applied when `corrected`, as the timetable applies it: what
/// a restore preview compares. None when the record names no published day.
pub fn recorded_exam(
    workspace: &Value,
    rooms: &Rooms,
    change: &Value,
    corrected: bool,
) -> Option<ExamView> {
    let term = change
        .pointer("/base/term")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let courses = term_courses(workspace, term);
    let mut view = removed_view(change, rooms, term, &courses)?;
    if corrected {
        let teaching = teaching_periods(workspace).unwrap_or_default();
        apply_override(&mut view, change, rooms, &courses, &teaching);
    }
    Some(view)
}

/// A corrected exam that left the timetable, rebuilt from the published facts
/// its correction recorded.
pub(super) fn removed_view(
    change: &Value,
    rooms: &Rooms,
    term: &str,
    courses: &[&Value],
) -> Option<ExamView> {
    let key = text(change, "targetKey")?;
    let base = change.get("base")?;
    let schedule = ExamSchedule {
        date: text(base, "date")?.into(),
        start_time: text(base, "startTime").and_then(canonical_clock),
        end_time: text(base, "endTime").and_then(canonical_clock),
        room: text(base, "room").unwrap_or_default().into(),
    };
    let course = text(base, "courseId").and_then(|id| {
        courses
            .iter()
            .copied()
            .find(|course| text(course, "id") == Some(id))
    });
    let room = rooms.printed(&schedule.room);
    Some(ExamView {
        id: key.into(),
        key: key.into(),
        kind: text(base, "kind").unwrap_or("exam").into(),
        origin: "published".into(),
        term: term.into(),
        course_id: course.and_then(|row| text(row, "id")).map(str::to_owned),
        auto_linked: course.is_some(),
        code: text(base, "code").unwrap_or_default().into(),
        title: text(base, "title").unwrap_or_default().into(),
        date: schedule.date.clone(),
        start_time: schedule.start_time.clone(),
        end_time: schedule.end_time.clone(),
        periods: None,
        room: room.raw,
        room_label: room.label,
        room_place: room.place,
        notes: None,
        color: course
            .map(display_color)
            .unwrap_or_else(|| "#c98245".into()),
        status: "scheduled".into(),
        source: schedule.clone(),
        edited: false,
        mark: None,
        conflict: Some(ExamConflict {
            base: schedule,
            removed: true,
        }),
    })
}

pub(super) fn apply_override(
    view: &mut ExamView,
    change: &Value,
    rooms: &Rooms,
    courses: &[&Value],
    teaching: &[TeachingPeriod],
) {
    if let Some(course_id) = text(change, "courseId") {
        let course = courses
            .iter()
            .copied()
            .find(|course| text(course, "id") == Some(course_id));
        view.course_id = course.and_then(|row| text(row, "id")).map(str::to_owned);
        view.auto_linked = false;
        view.color = course
            .map(display_color)
            .unwrap_or_else(|| "#c98245".into());
    }
    let filled = |name| text(change, name).filter(|value| !value.trim().is_empty());
    let clock_value = |name| filled(name).and_then(canonical_clock);
    if let Some(date) = filled("date") {
        view.date = date.into();
    }
    let timed = if let (Some(start), Some(end)) = (clock_value("startTime"), clock_value("endTime"))
    {
        view.start_time = Some(start);
        view.end_time = Some(end);
        view.periods = None;
        true
    } else if let Some(range) = period_range(change, teaching) {
        let clock = clock(teaching, range);
        view.periods = Some(range);
        view.start_time = clock.as_ref().map(|pair| pair.0.clone());
        view.end_time = clock.map(|pair| pair.1);
        true
    } else {
        false
    };
    if let Some(room) = filled("room").filter(|room| *room != view.room) {
        view.room = room.into();
        view.room_label = room.into();
        view.room_place = None;
    }
    if let Some(title) = filled("title") {
        view.title = title.into();
    }
    view.mark = text(change, "mark").map(str::to_owned);
    match view.mark.as_deref() {
        Some("cancelled") => view.status = "cancelled".into(),
        Some(kind @ ("exam" | "quiz" | "class")) => {
            view.kind = kind.into();
            view.status = "scheduled".into();
        }
        _ => {}
    }
    view.edited = filled("title").is_some()
        || view.date != view.source.date
        || view.start_time != view.source.start_time
        || view.end_time != view.source.end_time
        || view.room != view.source.room;
    // A corrected field conflicts when the published value moved away from
    // the one the user corrected and does not already agree with the user.
    // Another spelling of a room is the same room (`crate::rooms`).
    if view.conflict.is_none() {
        if let Some(base) = change.get("base").and_then(base_schedule) {
            use crate::text::merge::three_way;
            use crate::text::merge::Changed::Conflict;
            let source = &view.source;
            let clock = |start: &Option<String>, end: &Option<String>| (start.clone(), end.clone());
            let date = filled("date").is_some()
                && three_way(&base.date, &view.date, &source.date) == Conflict;
            let time = timed
                && three_way(
                    &clock(&base.start_time, &base.end_time),
                    &clock(&view.start_time, &view.end_time),
                    &clock(&source.start_time, &source.end_time),
                ) == Conflict;
            let room = filled("room").is_some() && {
                let [base, mine, theirs] =
                    [&base.room, &view.room, &source.room].map(|raw| rooms.table().identity(raw));
                three_way(&base, &mine, &theirs) == Conflict
            };
            if date || time || room {
                view.conflict = Some(ExamConflict {
                    base,
                    removed: false,
                });
            }
        }
    }
}

/// What a correction records about the exam it corrects: the published
/// schedule it was made against, and who the exam is, to follow it when the
/// timetable renames its row and to show it if the row is removed.
pub(super) fn base_record(view: &ExamView, schedule: &ExamSchedule) -> Value {
    json!({
        "date": schedule.date,
        "startTime": schedule.start_time,
        "endTime": schedule.end_time,
        "room": schedule.room,
        "term": view.term,
        "code": view.code,
        "kind": if view.kind == "class" { "class" } else { "exam" },
        "title": view.title,
        "courseId": view.course_id,
    })
}

pub(super) fn base_schedule(base: &Value) -> Option<ExamSchedule> {
    Some(ExamSchedule {
        date: text(base, "date")?.into(),
        start_time: text(base, "startTime").map(str::to_owned),
        end_time: text(base, "endTime").map(str::to_owned),
        room: text(base, "room").unwrap_or_default().into(),
    })
}
