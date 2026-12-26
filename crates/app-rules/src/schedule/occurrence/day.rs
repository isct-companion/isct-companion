//! A day's agenda: the classes that take place, the published exams among
//! them and the person's weekly events.
use super::contracts::{Occurrence, OccurrenceKind};
use super::courses::course_note;
use super::events::personal_occurrences;
use super::sessions::CourseSessions;
use crate::error::RuleError;
use crate::rooms::RoomText;
use crate::schedule::agenda_layout::finalize_agenda;
use crate::schedule::course_scope::PlanState;
use crate::schedule::exams::ExamView;
use crate::workspace::contracts::PersonalEvent;
use crate::workspace::periods::canonical_clock;
use crate::workspace::rows;
#[cfg(test)]
use serde_json::Value;

#[derive(Clone, Copy, Debug)]
pub(crate) struct AgendaOptions {
    pub include_personal: bool,
    pub(crate) include_cancelled_courses: bool,
    /// Drafts kept as candidates: the timetable draws them, but they are only
    /// being weighed, so what is attended (Today, reminders) leaves them out.
    pub(crate) include_candidates: bool,
}

#[cfg(test)]
impl Default for AgendaOptions {
    fn default() -> Self {
        Self {
            include_personal: true,
            include_cancelled_courses: false,
            include_candidates: true,
        }
    }
}

impl CourseSessions<'_> {
    /// The term's classes and exams on `date`, in the order the sources list
    /// them; `finalize_agenda` sorts a day and lays it out.
    pub(crate) fn blocks_on(
        &self,
        date: &str,
        options: AgendaOptions,
    ) -> Result<Vec<Occurrence>, RuleError> {
        let mut blocks = self.resolved_on(date)?.blocks.clone();
        for block in &mut blocks {
            block.term_id = Some(self.term.clone());
            let state = self.only_planned(block).then(|| {
                let id = block.course_id.as_deref().unwrap_or_default();
                self.states.get(id).copied().unwrap_or_default()
            });
            // A class attended without registering is held all the same: it
            // is drawn as one, with its own mark.
            block.planned = state
                .is_some_and(|state| state != PlanState::Attending)
                .then_some(true);
            block.candidate = (state == Some(PlanState::Candidate)).then_some(true);
            block.attending = (state == Some(PlanState::Attending)).then_some(true);
            block.note = self.note_of(block);
            if self.is_published_exam(&block.key) {
                block.usual_room = self.usual_room_if_elsewhere(block);
            }
        }
        if !options.include_cancelled_courses {
            blocks.retain(|block| block.cancelled != Some(true));
        }
        if !options.include_candidates {
            blocks.retain(|block| block.candidate != Some(true));
        }
        Ok(blocks)
    }

    /// The keys of the sessions on `date` the person cancelled.
    pub(crate) fn cancelled_by_person(
        &self,
        date: &str,
    ) -> Result<std::collections::BTreeSet<String>, RuleError> {
        Ok(self.resolved_on(date)?.cancelled_by_person.clone())
    }

    fn only_planned(&self, block: &Occurrence) -> bool {
        let course_id = block.course_id.as_deref();
        course_id.is_some_and(|id| !self.enrolled.contains(id))
    }

    fn note_of(&self, block: &Occurrence) -> Option<String> {
        let id = block.course_id.as_deref()?;
        self.courses
            .iter()
            .find(|course| course.meta.id == id)
            .and_then(course_note)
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
            .filter_map(|row| Some(RoomText::typed(row.room.as_deref()?.trim())));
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
        options: AgendaOptions,
    ) -> Result<Vec<Occurrence>, RuleError> {
        let mut blocks = self.blocks_on(date, options)?;
        if options.include_personal {
            let events: Vec<_> = rows::all::<PersonalEvent>(self.workspace)
                .filter(|event| event.term_id == self.term)
                .collect();
            blocks.extend(personal_occurrences(date, events.iter())?);
        }
        finalize_agenda(blocks, &self.periods)
    }
}

/// The block of a row of the exam timetable. None for one whose times are not
/// known, or which does not take place: of those, only the one the person
/// cancelled is a block, which holds its slot cancelled.
pub(super) fn published_block(exam: &ExamView) -> Option<Occurrence> {
    let cancelled = exam.status != "scheduled";
    if cancelled && exam.mark.as_deref() != Some("cancelled") {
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
        note: None,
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
        candidate: None,
        attending: None,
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
    sessions.agenda_on(date, options)
}
