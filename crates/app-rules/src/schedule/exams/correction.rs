//! What a stored correction says: the fields it changes on a view, and the
//! published facts it was made against (its `base`), written and read back.
use super::published::{clock, course_color, period_range, TermCourses};
use super::view::{ExamConflict, ExamSchedule, ExamView};
use crate::rooms::Rooms;
use crate::workspace::contracts::{ExamBase, ScheduleChange, Workspace};
use crate::workspace::periods::{canonical_clock, teaching_periods, TeachingPeriod};
use crate::workspace::session_mark::SessionMark;

/// A corrected exam as the published facts its correction recorded read, with
/// the correction applied when `corrected`, as the timetable applies it: what
/// a restore preview compares. None when the record names no published day.
pub fn recorded_exam(
    workspace: &Workspace,
    rooms: &Rooms,
    change: &ScheduleChange,
    corrected: bool,
) -> Option<ExamView> {
    let term = &change.base.as_ref()?.term;
    let courses = TermCourses::new(workspace, term);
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
    change: &ScheduleChange,
    rooms: &Rooms,
    term: &str,
    courses: &TermCourses,
) -> Option<ExamView> {
    let key = &change.target_key;
    let base = change.base.as_ref()?;
    let schedule = ExamSchedule {
        date: base.date.clone(),
        start_time: base.start_time.as_deref().and_then(canonical_clock),
        end_time: base.end_time.as_deref().and_then(canonical_clock),
        room: base.room.clone(),
    };
    let course = base.course_id.as_deref().and_then(|id| courses.find(id));
    let room = rooms.printed(&schedule.room);
    Some(ExamView {
        id: key.into(),
        key: key.into(),
        kind: base.kind.clone(),
        origin: "published".into(),
        term: term.into(),
        course_id: course.map(|course| course.meta.id.clone()),
        auto_linked: course.is_some(),
        code: base.code.clone(),
        title: base.title.clone(),
        date: schedule.date.clone(),
        start_time: schedule.start_time.clone(),
        end_time: schedule.end_time.clone(),
        periods: None,
        room: room.raw,
        room_label: room.label,
        room_place: room.place,
        notes: None,
        color: course_color(course),
        status: "scheduled".into(),
        source: schedule.clone(),
        edited: false,
        mark: None,
        conflict: Some(ExamConflict { base: schedule, removed: true }),
    })
}

pub(super) fn apply_override(
    view: &mut ExamView,
    change: &ScheduleChange,
    rooms: &Rooms,
    courses: &TermCourses,
    teaching: &[TeachingPeriod],
) {
    if let Some(course_id) = &change.course_id {
        let course = courses.find(course_id);
        view.course_id = course.map(|course| course.meta.id.clone());
        view.auto_linked = false;
        view.color = course_color(course);
    }
    let filled = |value: &Option<String>| value.clone().filter(|value| !value.trim().is_empty());
    let clock_value = |value| filled(value).as_deref().and_then(canonical_clock);
    let (new_date, new_room, new_title) =
        (filled(&change.date), filled(&change.room), filled(&change.title));
    if let Some(date) = &new_date {
        view.date.clone_from(date);
    }
    let timed = if let (Some(start), Some(end)) =
        (clock_value(&change.start_time), clock_value(&change.end_time))
    {
        view.start_time = Some(start);
        view.end_time = Some(end);
        view.periods = None;
        true
    } else if let Some(range) = change.periods.and_then(|pair| period_range(pair, teaching)) {
        let clock = clock(teaching, range);
        view.periods = Some(range);
        view.start_time = clock.as_ref().map(|pair| pair.0.clone());
        view.end_time = clock.map(|pair| pair.1);
        true
    } else {
        false
    };
    if let Some(room) = new_room.as_ref().filter(|room| **room != view.room) {
        view.room.clone_from(room);
        view.room_label.clone_from(room);
        view.room_place = None;
    }
    if let Some(title) = &new_title {
        view.title.clone_from(title);
    }
    view.mark = change.mark.as_ref().map(|mark| mark.as_str().to_owned());
    if let Some(mark) = &change.mark {
        if *mark == SessionMark::Cancelled {
            view.status = "cancelled".into();
        } else {
            view.kind = mark.as_str().to_owned();
            view.status = "scheduled".into();
        }
    }
    view.edited = new_title.is_some()
        || view.date != view.source.date
        || view.start_time != view.source.start_time
        || view.end_time != view.source.end_time
        || view.room != view.source.room;
    // A corrected field conflicts when the published value moved away from
    // the one the user corrected and does not already agree with the user.
    // Another spelling of a room is the same room (`crate::rooms`).
    if view.conflict.is_none() {
        if let Some(base) = change.base.as_ref().map(base_schedule) {
            use crate::text::merge::three_way;
            use crate::text::merge::Changed::Conflict;
            let source = &view.source;
            let clock = |start: &Option<String>, end: &Option<String>| (start.clone(), end.clone());
            let date =
                new_date.is_some() && three_way(&base.date, &view.date, &source.date) == Conflict;
            let time = timed
                && three_way(
                    &clock(&base.start_time, &base.end_time),
                    &clock(&view.start_time, &view.end_time),
                    &clock(&source.start_time, &source.end_time),
                ) == Conflict;
            let room = new_room.is_some() && {
                let [base, mine, theirs] =
                    [&base.room, &view.room, &source.room].map(|raw| rooms.table().identity(raw));
                three_way(&base, &mine, &theirs) == Conflict
            };
            if date || time || room {
                view.conflict = Some(ExamConflict { base, removed: false });
            }
        }
    }
}

/// What a correction records about the exam it corrects: the published
/// schedule it was made against, and who the exam is, to follow it when the
/// timetable renames its row and to show it if the row is removed.
pub(super) fn base_record(view: &ExamView, schedule: &ExamSchedule) -> ExamBase {
    let kind = if view.kind == "class" {
        "class"
    } else {
        "exam"
    };
    ExamBase {
        date: schedule.date.clone(),
        start_time: schedule.start_time.clone(),
        end_time: schedule.end_time.clone(),
        room: schedule.room.clone(),
        term: view.term.clone(),
        code: view.code.clone(),
        kind: kind.into(),
        title: view.title.clone(),
        course_id: view.course_id.clone(),
    }
}

pub(super) fn base_schedule(base: &ExamBase) -> ExamSchedule {
    ExamSchedule {
        date: base.date.clone(),
        start_time: base.start_time.clone(),
        end_time: base.end_time.clone(),
        room: base.room.clone(),
    }
}
