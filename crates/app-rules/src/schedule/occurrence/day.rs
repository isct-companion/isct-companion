//! A day's agenda: the classes that take place, the published exams among
//! them and the person's weekly events.
use super::contracts::{Occurrence, OccurrenceKind};
use super::events::personal_occurrences;
use super::sessions::{weekly_session, CourseSessions};
use crate::error::RuleError;
use crate::rooms::RoomText;
use crate::schedule::agenda_layout::finalize_agenda;
use crate::schedule::exams::ExamView;
use crate::workspace::contracts::PersonalEvent;
use crate::workspace::periods::canonical_clock;
use crate::workspace::records::text;
use crate::workspace::rows;
#[cfg(test)]
use serde_json::Value;

#[derive(Clone, Copy, Debug)]
pub(crate) struct AgendaOptions {
    pub include_personal: bool,
    pub(crate) include_cancelled_courses: bool,
}

#[cfg(test)]
impl Default for AgendaOptions {
    fn default() -> Self {
        Self {
            include_personal: true,
            include_cancelled_courses: false,
        }
    }
}

impl CourseSessions<'_> {
    /// The term's classes and exams on `date`, in the order the sources list
    /// them; `finalize_agenda` sorts a day and lays it out.
    pub(crate) fn blocks_on(
        &self,
        date: &str,
        published: &[ExamView],
        include_cancelled: bool,
    ) -> Result<Vec<Occurrence>, RuleError> {
        let exams: Vec<_> = published.iter().filter(|exam| exam.date == date).collect();
        let mut blocks = self.classes_on(date)?;
        blocks.retain(|block| !gives_way(block, &exams));
        let classes = blocks.len();
        blocks.extend(
            exams
                .into_iter()
                .filter_map(|exam| published_block(exam, include_cancelled)),
        );
        for block in &mut blocks {
            block.term_id = Some(self.term.clone());
            block.planned = self.only_planned(block).then_some(true);
        }
        for exam in &mut blocks[classes..] {
            exam.usual_room = self.usual_room_if_elsewhere(exam);
        }
        if !include_cancelled {
            blocks.retain(|block| block.cancelled != Some(true));
        }
        Ok(blocks)
    }

    fn only_planned(&self, block: &Occurrence) -> bool {
        let course_id = block.course_id.as_deref();
        course_id.is_some_and(|id| !self.enrolled.contains(id))
    }

    /// The course's usual rooms when a linked exam that takes place meets
    /// elsewhere: the rooms of its weekly meetings and intensive days, as the
    /// course record states them, not a single session the person re-roomed.
    fn usual_room_if_elsewhere(&self, exam: &Occurrence) -> Option<String> {
        if exam.kind != OccurrenceKind::Exam
            || exam.planned == Some(true)
            || exam.cancelled == Some(true)
        {
            return None;
        }
        let course_id = exam.course_id.as_deref()?;
        let course = self
            .courses
            .iter()
            .find(|course| course.meta.id == course_id)?;
        let weekly = course
            .meetings
            .iter()
            .map(|meeting| course.room(self.rooms, meeting.room.trim()));
        let intensive = self
            .intensive_schedules(course_id)
            .filter_map(|row| Some(RoomText::typed(text(row, "room")?.trim())));
        let usual: Vec<_> = weekly
            .chain(intensive)
            .filter(|room| !room.raw.is_empty())
            .collect();
        let raw: Vec<_> = usual.iter().map(|room| room.raw.as_str()).collect();
        if !self.rooms.elsewhere(&exam.room, &raw) {
            return None;
        }
        let mut shown: Vec<String> = Vec::new();
        for room in usual {
            if !shown.contains(&room.label) {
                shown.push(room.label);
            }
        }
        Some(shown.join(" / "))
    }

    pub(crate) fn agenda_on(
        &self,
        date: &str,
        published: &[ExamView],
        options: AgendaOptions,
    ) -> Result<Vec<Occurrence>, RuleError> {
        let mut blocks = self.blocks_on(date, published, options.include_cancelled_courses)?;
        if options.include_personal {
            let events: Vec<_> = rows::all::<PersonalEvent>(self.workspace)
                .filter(|event| event.term_id == self.term)
                .collect();
            blocks.extend(personal_occurrences(date, events.iter())?);
        }
        finalize_agenda(blocks, &self.periods)
    }
}

/// `approach/calendar-actual-dates`: the exam timetable states what a course
/// does that day, so the day's rows replace its weekly sessions; only a
/// session the person says still runs stays beside them.
fn gives_way(block: &Occurrence, exams: &[&ExamView]) -> bool {
    weekly_session(&block.key)
        && !runs_anyway(block)
        && exams
            .iter()
            .filter_map(|exam| exam.replaced_course())
            .any(|id| block.course_id.as_deref() == Some(id))
}

/// A class session the person moved, re-roomed or marked as running. A
/// session they marked as an exam or a quiz says what the timetable says and
/// gives way to it.
fn runs_anyway(block: &Occurrence) -> bool {
    block.kind == OccurrenceKind::Course
        && block.overridden == Some(true)
        && block.cancelled != Some(true)
}

/// The block of a row of the exam timetable. None for one whose times are not
/// known, or which does not take place: of those, only the one the person
/// cancelled can be shown.
fn published_block(exam: &ExamView, include_cancelled: bool) -> Option<Occurrence> {
    let cancelled = exam.status != "scheduled";
    if cancelled && !(include_cancelled && exam.mark.as_deref() == Some("cancelled")) {
        return None;
    }
    let id = exam.course_id.as_ref()?;
    let start = canonical_clock(exam.start_time.as_deref()?)?;
    let end = canonical_clock(exam.end_time.as_deref()?)?;
    if start >= end {
        return None;
    }
    Some(Occurrence {
        key: exam.key.clone(),
        id: id.clone(),
        kind: if exam.kind == "class" {
            OccurrenceKind::Course
        } else {
            OccurrenceKind::Exam
        },
        term_id: None,
        course_id: Some(id.clone()),
        date: exam.date.clone(),
        title: exam.title.clone(),
        subtitle: Some(exam.code.clone()),
        room: exam.room.clone(),
        room_label: exam.room_label.clone(),
        room_place: exam.room_place.clone(),
        periods: exam.periods,
        start_time: start.clone(),
        end_time: end.clone(),
        end_date: None,
        color: exam.color.clone(),
        conflict: None,
        dim: None,
        cancelled: cancelled.then_some(true),
        conflict_with: None,
        overridden: exam.edited.then_some(true),
        alternation: None,
        planned: None,
        quiz: (exam.kind == "quiz").then_some(true),
        source_changed: exam.conflict.is_some().then_some(true),
        usual_room: None,
        grid: None,
        room_editable: None,
        mark: None,
    })
}

#[cfg(test)]
pub(crate) fn occurrences_on_date(
    workspace: &Value,
    term: &str,
    date: &str,
    options: AgendaOptions,
) -> Result<Vec<Occurrence>, RuleError> {
    let rooms = crate::rooms::Rooms::default();
    let sessions = CourseSessions::new(workspace, &rooms, term)?;
    sessions.agenda_on(date, &[], options)
}
