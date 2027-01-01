//! What a stored correction says: the fields it changes on a view, and the
//! published facts it was made against (its `base`), written and read back.
use super::published::{course_color, ExamClock, TermExams};
use super::view::{ExamConflict, ExamSchedule, ExamView};
use crate::rooms::Rooms;
use crate::text::merge::{three_way, Changed};
use crate::workspace::contracts::{ExamBase, ScheduleChange, Workspace};
use crate::workspace::periods::canonical_clock;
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
    let exams = TermExams::new(workspace, rooms, &change.base.as_ref()?.term);
    let mut view = exams.removed(change)?;
    if corrected {
        exams.correct(&mut view, change);
    }
    Some(view)
}

impl TermExams<'_, '_> {
    /// A corrected exam that left the timetable, rebuilt from the published
    /// facts its correction recorded.
    pub(super) fn removed(&self, change: &ScheduleChange) -> Option<ExamView> {
        let key = &change.target_key;
        let base = change.base.as_ref()?;
        let recorded = base.schedule();
        let clock = |time: Option<String>| time.as_deref().and_then(canonical_clock);
        let schedule = ExamSchedule {
            start_time: clock(recorded.start_time),
            end_time: clock(recorded.end_time),
            ..recorded
        };
        let course = base.course_id.as_deref();
        let course = course.and_then(|id| self.courses.find(id));
        let room = self.rooms.printed(&schedule.room);
        Some(ExamView {
            id: key.into(),
            key: key.into(),
            kind: base.kind.clone(),
            origin: "published".into(),
            term: self.term.into(),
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

    /// Puts the person's `change` over the exam as published.
    pub(super) fn correct(&self, view: &mut ExamView, change: &ScheduleChange) {
        if let Some(course_id) = &change.course_id {
            let course = self.courses.find(course_id);
            view.course_id = course.map(|course| course.meta.id.clone());
            view.auto_linked = false;
            view.color = course_color(course);
        }
        let own = self.own_schedule(change);
        let title = given(&change.title);
        own.put_on(view);
        if let Some(title) = title {
            view.title = title.to_owned();
        }
        if let Some(mark) = &change.mark {
            view.mark = Some(mark.as_str().to_owned());
            if *mark == SessionMark::Cancelled {
                view.status = "cancelled".into();
            } else {
                view.kind = mark.as_str().to_owned();
                view.status = "scheduled".into();
            }
        }
        view.edited = title.is_some() || view.schedule() != view.source;

        if view.conflict.is_none() {
            let base = change.base.as_ref().map(ExamBase::schedule);
            let moved = base.filter(|base| self.moved_away(base, view, &own));
            view.conflict = moved.map(|base| ExamConflict { base, removed: false });
        }
    }

    /// The date, the times and the room `change` gives the exam, its own times
    /// before those of its periods.
    fn own_schedule<'c>(&self, change: &'c ScheduleChange) -> OwnSchedule<'c> {
        let time = |time| given(time).and_then(canonical_clock);
        let clock = match (time(&change.start_time), time(&change.end_time)) {
            (Some(start), Some(end)) => Some(ExamClock { periods: None, start, end }),
            _ => change.periods.and_then(|pair| self.clock(pair)),
        };
        OwnSchedule {
            date: given(&change.date),
            clock,
            room: given(&change.room),
        }
    }

    /// Whether the published value of a field the person corrected moved away
    /// from the one they corrected and does not already agree with them.
    /// Another spelling of a room is the same room (`crate::rooms`).
    fn moved_away(&self, base: &ExamSchedule, view: &ExamView, own: &OwnSchedule) -> bool {
        fn conflict<T: PartialEq>([base, mine, theirs]: [T; 3]) -> bool {
            three_way(&base, &mine, &theirs) == Changed::Conflict
        }
        let mine = view.schedule();
        let versions = [base, &mine, &view.source];
        let table = self.rooms.table();
        own.date.is_some() && conflict(versions.map(|exam| &exam.date))
            || own.clock.is_some()
                && conflict(versions.map(|exam| (&exam.start_time, &exam.end_time)))
            || own.room.is_some() && conflict(versions.map(|exam| table.identity(&exam.room)))
    }
}

/// What a correction gives an exam of its own.
struct OwnSchedule<'a> {
    date: Option<&'a str>,
    clock: Option<ExamClock>,
    room: Option<&'a str>,
}

impl OwnSchedule<'_> {
    fn put_on(&self, view: &mut ExamView) {
        if let Some(date) = self.date {
            view.date = date.to_owned();
        }
        if let Some(clock) = &self.clock {
            view.periods = clock.periods;
            view.start_time = Some(clock.start.clone());
            view.end_time = Some(clock.end.clone());
        }
        if let Some(room) = self.room.filter(|room| *room != view.room) {
            view.room = room.to_owned();
            view.room_label = room.to_owned();
            view.room_place = None;
        }
    }
}

/// A field of a correction that says something.
fn given(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|value| !value.trim().is_empty())
}

impl ExamView {
    fn schedule(&self) -> ExamSchedule {
        ExamSchedule {
            date: self.date.clone(),
            start_time: self.start_time.clone(),
            end_time: self.end_time.clone(),
            room: self.room.clone(),
        }
    }

    /// What a correction records about the exam it corrects: the published
    /// `schedule` it was made against, and who the exam is, to follow it when
    /// the timetable renames its row and to show it if the row is removed.
    pub(super) fn base_record(&self, schedule: ExamSchedule) -> ExamBase {
        let kind = if self.kind == "class" {
            "class"
        } else {
            "exam"
        };
        ExamBase {
            date: schedule.date,
            start_time: schedule.start_time,
            end_time: schedule.end_time,
            room: schedule.room,
            term: self.term.clone(),
            code: self.code.clone(),
            kind: kind.into(),
            title: self.title.clone(),
            course_id: self.course_id.clone(),
        }
    }
}

impl ExamBase {
    pub(super) fn schedule(&self) -> ExamSchedule {
        ExamSchedule {
            date: self.date.clone(),
            start_time: self.start_time.clone(),
            end_time: self.end_time.clone(),
            room: self.room.clone(),
        }
    }
}
