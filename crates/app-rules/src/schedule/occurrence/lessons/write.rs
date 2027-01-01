//! The person's changes to class sessions (slotledger `ftq4h5`): each finds
//! its lesson through the agenda's own reading (`CourseSessions::locate`), so
//! the lesson a form was opened on is the lesson the write changes.
use super::{block_slot, clock_time, spans_meet, CourseSessions, LocatedLesson};
use crate::error::RuleError;
use crate::rooms::Rooms;
use crate::schedule::course_scope::placement_terms;
use crate::schedule::exams::ExamCorrection;
use crate::schedule::lesson_plan::ClassDayDraft;
use crate::schedule::occurrence::contracts::Occurrence;
use crate::schedule::occurrence::courses::meeting_occurrence;
use crate::schedule::school_reads::SchoolReads;
use crate::schedule::session_diff::{
    layers, record_content, Availability, Base, Delta, Draft, Edit, Exam, Target, UserEdits,
};
use crate::workspace::contracts::{SessionRecord, Workspace};
use crate::workspace::dates::{parse_civil_date, weekday};
use crate::workspace::rows;
use crate::workspace::session_mark::SessionMark;
use chrono::NaiveDate;
use std::collections::BTreeSet;

/// One change of the person's to a class session, as the calendar, the exam
/// form and the course page ask for it.
#[derive(Clone, Debug)]
pub enum SessionChange {
    Mark(SessionMark),
    /// Takes the mark and the exam's own date, time and room away: the
    /// lesson follows the published one again.
    Unmark,
    /// The room of this class alone; empty follows the published one.
    /// `seen` is the published room the form showed (`ClassRoom::seen`): a
    /// room the school changed since is the person's to decide.
    Room {
        room: String,
        seen: Option<String>,
    },
    Exam(ExamCorrection),
}

/// What a change to a course's sessions stores (slotledger `ftq4h5`): the
/// course's records before it and after it. An undo puts `before` back.
#[derive(Clone, Debug)]
pub struct SessionWrite {
    pub course: String,
    pub before: UserEdits,
    pub after: UserEdits,
}

/// The records a session write stores: each with its id, or none for a new
/// one the store gives an id; and the ids of the records it deletes.
pub type RecordWrites = (Vec<(Option<String>, SessionRecord)>, Vec<String>);

impl SessionWrite {
    pub fn writes(&self) -> Result<RecordWrites, RuleError> {
        let (before, after) = (self.before.records(), self.after.records());
        let mut put = Vec::new();
        for (id, record) in after {
            let was = before.get(id);
            let same =
                was.is_some_and(|was| was.target == record.target && was.delta == record.delta);
            if !same || !self.rewritten(id).is_empty() {
                let stored = was.map(|_| id.clone());
                put.push((stored, record_content(&self.course, record)?));
            }
        }
        let gone = before.keys().filter(|id| !after.contains_key(*id));
        Ok((put, gone.cloned().collect()))
    }

    /// The units of the record `id` this write writes, a value it keeps
    /// included: what a choice of the record's lesson decides with it
    /// (`UserEdits::put`). The store stamps each as written now.
    pub fn rewritten(&self, id: &str) -> BTreeSet<String> {
        let Some(after) = self.after.records().get(id) else {
            return BTreeSet::new();
        };
        let before = self.before.records().get(id);
        let was = |unit: &String| before.and_then(|record| record.written.get(unit));
        let new = after
            .written
            .iter()
            .filter(|(unit, at)| was(unit) != Some(*at));
        new.map(|(unit, _)| unit.clone()).collect()
    }
}

/// The person's layer of `course` as the workspace stores it.
pub fn person_layer(workspace: &Workspace, course: &str) -> UserEdits {
    layers(rows::visible(&workspace.session_records))
        .remove(course)
        .unwrap_or_else(|| UserEdits::empty(course))
}

/// The person's `change` to the class session `key` names.
pub fn session_write(
    workspace: &Workspace,
    school: &SchoolReads,
    key: &str,
    change: SessionChange,
) -> Result<SessionWrite, RuleError> {
    let lesson = lesson_to_change(workspace, school, key, None)?;
    let before = person_layer(workspace, &lesson.course);
    let after = change_lesson(&lesson.base, &before, lesson.at, change)?;
    Ok(SessionWrite {
        course: lesson.course,
        before,
        after,
    })
}

/// The class-days editor's draft for one course in one write (slotledger
/// `3eb157`): the dates it adds become lessons of the person's own, or mark
/// a session the calendar cancelled that day as running; the added lessons
/// it takes away go; then each session gets its mark, the ones just added
/// included.
pub fn class_days_write(
    workspace: &Workspace,
    school: &SchoolReads,
    course_id: &str,
    draft: &ClassDayDraft,
) -> Result<SessionWrite, RuleError> {
    let before = person_layer(workspace, course_id);
    let mut user = before.clone();
    for date in &draft.remove {
        let day = parse_civil_date(date)?;
        let changed = user.changes.keys().copied();
        let added: Vec<_> = changed
            .filter(|key| key.added && key.slot.date == day)
            .collect();
        for target in added {
            user = user.put(target, Delta::default());
        }
    }
    for date in &draft.add {
        let (base, block) = added_day(workspace, school, course_id, date, &user)?;
        let block = block.ok_or_else(|| {
            RuleError::InvalidInput("the course has no class time that weekday".into())
        })?;
        let slot = block_slot(&block).ok_or_else(no_class)?;
        let at = base.named(Target::published(slot));
        user = if cancelled_here(&base, &user, at) {
            change_lesson(&base, &user, at, SessionChange::Mark(SessionMark::Class))?
        } else {
            let form = base.extra(&user, slot)?;
            let room = Draft {
                room: Edit::Set(Some(block.room.clone()).filter(|room| !room.is_empty())),
                ..Draft::default()
            };
            user.change(&form, room)?
        };
    }
    for mark in &draft.marks {
        let lesson = lesson_to_change(workspace, school, &mark.key, Some(&user))?;
        user = change_lesson(&lesson.base, &user, lesson.at, SessionChange::Mark(mark.mark))?;
    }
    Ok(SessionWrite {
        course: course_id.to_owned(),
        before,
        after: user,
    })
}

fn no_class() -> RuleError {
    RuleError::InvalidInput("Choose a class session.".into())
}

/// The mark the lesson `at` shows: the person's, else the published one.
fn shown_mark(base: &Base, user: &UserEdits, at: Target) -> SessionMark {
    user.changes
        .get(&at)
        .and_then(|d| d.mark.as_ref().map(|mark| mark.mine))
        .or_else(|| base.get(at.slot).filter(|_| !at.added).map(|l| l.mark))
        .unwrap_or(SessionMark::Class)
}

/// An exam or a quiz has a room of its own (`SessionChange::Exam`), not a
/// class room: the room form and its write both refuse it.
pub(crate) fn keeps_own_room(mark: SessionMark) -> bool {
    matches!(mark, SessionMark::Exam | SessionMark::Quiz)
}

pub(crate) fn exam_room() -> RuleError {
    RuleError::InvalidInput(
        "An exam or a quiz keeps its own room: change it with the exam's form.".into(),
    )
}

/// The course's published lessons over the dates a read of `date` reaches,
/// and the block of its usual class that weekday (or its first meeting),
/// where an added date is drawn.
fn added_day(
    workspace: &Workspace,
    school: &SchoolReads,
    course_id: &str,
    date: &str,
    user: &UserEdits,
) -> Result<(Base, Option<Occurrence>), RuleError> {
    for term in placement_terms(workspace) {
        let sessions = CourseSessions::for_term(workspace, school, &term)?;
        let range = sessions.range.as_ref();
        if !range.is_some_and(|range| range.contains(date)) {
            continue;
        }
        let Some(course) = sessions.courses.iter().find(|row| row.meta.id == course_id) else {
            continue;
        };
        let dates = sessions.term_reach(course_id, Some(user));
        let feeds = sessions.course_day(course_id, &dates)?.feeds;
        let base = Base::fold(course_id, &sessions.periods, Availability::Complete, feeds)?;
        let weekday = weekday(date)?;
        let mut meetings = course.meetings.iter();
        let that_day = meetings.find(|meeting| meeting.days.contains(&weekday));
        let usual = that_day.or_else(|| course.meetings.first());
        let key = format!("{course_id}-extra-{date}");
        let block = usual.and_then(|meeting| {
            meeting_occurrence(course, meeting, key, date, sessions.rooms, &sessions.periods)
        });
        return Ok((base, block));
    }
    Err(RuleError::InvalidInput("the date is outside the course's quarters".into()))
}

/// The lesson a write changes, with its course's published lessons over the
/// whole term.
struct LessonToChange {
    course: String,
    base: Base,
    at: Target,
}

/// The lesson `key` names over the person's layer `layer` (theirs as stored
/// when none).
fn lesson_to_change(
    workspace: &Workspace,
    school: &SchoolReads,
    key: &str,
    layer: Option<&UserEdits>,
) -> Result<LessonToChange, RuleError> {
    for term in placement_terms(workspace) {
        let sessions = CourseSessions::for_term(workspace, school, &term)?;
        if let Some(LocatedLesson { course, at, .. }) = sessions.locate(key, layer)? {
            // The write reads the course's whole term, so the lessons either
            // side of the one it changes are known (`Delta::nearby`).
            let dates = sessions.term_reach(&course, layer.filter(|u| u.course() == course));
            let feeds = sessions.course_day(&course, &dates)?.feeds;
            let base = Base::fold(&course, &sessions.periods, Availability::Complete, feeds)?;
            return Ok(LessonToChange { course, base, at });
        }
    }
    Err(no_class())
}

/// Adding a date over a cancelled lesson restores that lesson.
pub(super) fn cancelled_here(base: &Base, user: &UserEdits, at: Target) -> bool {
    base.standing(at.slot, user)
        .is_some_and(|(shown, held)| !held && spans_meet(shown.when, at.slot, base.clock()))
}

/// One change to the lesson `at` of the person's layer.
pub(super) fn change_lesson(
    base: &Base,
    user: &UserEdits,
    at: Target,
    change: SessionChange,
) -> Result<UserEdits, RuleError> {
    let mut form = base.open(user, &base.reference(at))?;
    if let SessionChange::Room { seen: Some(seen), .. } = &change {
        form = form.seeing_room(seen);
    }
    let shown_mark = shown_mark(base, user, at);
    let draft = match change {
        SessionChange::Mark(mark) => Draft {
            mark: Edit::Set(mark),
            ..Draft::default()
        },
        SessionChange::Unmark => Draft {
            mark: Edit::Follow,
            exam: Edit::Follow,
            ..Draft::default()
        },
        SessionChange::Room { room, .. } => {
            if keeps_own_room(shown_mark) {
                return Err(exam_room());
            }
            let room = room.trim().to_owned();
            Draft {
                room: if room.is_empty() {
                    Edit::Follow
                } else {
                    Edit::Set(Some(room))
                },
                ..Draft::default()
            }
        }
        SessionChange::Exam(correction) => {
            // Only a lesson marked as an exam or a quiz has an exam's own
            // date, time and room.
            if !keeps_own_room(shown_mark) {
                return Err(RuleError::ExamUnavailable);
            }
            Draft {
                exam: exam_edit(correction, at.slot.date)?,
                ..Draft::default()
            }
        }
    };
    user.change(&form, draft)
}

/// What the exam's form makes of a marked lesson's own exam: one that says
/// nothing apart from the lesson's `day` follows the published one.
fn exam_edit(form: ExamCorrection, day: NaiveDate) -> Result<Edit<Option<Exam>>, RuleError> {
    let filled = |value: Option<String>| {
        let value = value.map(|value| value.trim().to_owned());
        value.filter(|value| !value.is_empty())
    };
    let date = filled(form.date)
        .map(|date| parse_civil_date(&date))
        .transpose()?;
    let time = match (filled(form.start_time), filled(form.end_time)) {
        (None, None) => None,
        (Some(start), Some(end)) => {
            let time = clock_time(Some(&start), Some(&end));
            Some(time.ok_or_else(|| {
                RuleError::InvalidInput("Enter a valid start and end time.".into())
            })?)
        }
        _ => return Err(RuleError::InvalidInput("Enter both a start and an end time.".into())),
    };
    let exam = Exam {
        date: date.filter(|date| *date != day),
        time,
        room: filled(form.room),
    };
    let says_nothing = exam.date.is_none() && exam.time.is_none() && exam.room.is_none();
    Ok(if says_nothing {
        Edit::Follow
    } else {
        Edit::Set(Some(exam))
    })
}

/// Puts back what a session write changed, refused when a later change
/// touched the same lesson.
pub fn session_undo(workspace: &Workspace, done: &SessionWrite) -> Result<SessionWrite, RuleError> {
    let current = person_layer(workspace, &done.course);
    let after = current.undo(&done.before, &done.after)?;
    Ok(SessionWrite {
        course: done.course.clone(),
        before: current,
        after,
    })
}

/// A class session as the agenda finds it by key: its block before the
/// person's changes, and the room they gave it for that day only.
pub(crate) struct ResolvedSession {
    pub template: Occurrence,
    pub own_room: Option<String>,
    /// The mark the lesson shows, the person's included.
    pub mark: SessionMark,
}

/// The class session `key` names, read as the agenda reads it.
pub(crate) fn resolved_session(
    workspace: &Workspace,
    rooms: &Rooms,
    key: &str,
) -> Result<Option<ResolvedSession>, RuleError> {
    for term in placement_terms(workspace) {
        let sessions = CourseSessions::new(workspace, rooms, &term)?;
        let Some(LocatedLesson { lessons, at, .. }) = sessions.locate(key, None)? else {
            continue;
        };
        let Some(template) = lessons.templates.get(key).cloned() else {
            continue;
        };
        let change = lessons.user.changes.get(&at);
        let own_room = change.and_then(|d| d.room.as_ref()?.mine.clone());
        let mark = shown_mark(&lessons.base, &lessons.user, at);
        return Ok(Some(ResolvedSession { template, own_room, mark }));
    }
    Ok(None)
}

/// The room the person gave the class session `key` names for that day
/// only, if they gave one.
pub fn own_room(workspace: &Workspace, rooms: &Rooms, key: &str) -> Option<String> {
    resolved_session(workspace, rooms, key)
        .ok()
        .flatten()
        .and_then(|session| session.own_room)
}
