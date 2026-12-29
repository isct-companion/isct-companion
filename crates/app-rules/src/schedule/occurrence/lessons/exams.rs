//! The term's exams as the resolver leaves them: the one state the calendar
//! draws and the exam lists read.
use super::super::day::published_block;
use super::super::sessions::CourseSessions;
use crate::error::RuleError;
use crate::schedule::exams::ExamView;
use crate::schedule::occurrence::contracts::{Occurrence, OccurrenceKind};
use crate::workspace::dates::parse_civil_date;

/// One exam, quiz or exam-week class.
pub(crate) enum ResolvedExam<'a> {
    /// A row of the exam timetable with the person's corrections, and the
    /// session it resolves to, on whichever day that shows. None for one the
    /// calendar has no place for: without times or a course, called off by
    /// the school, or listed twice for one slot.
    Published(&'a ExamView, Option<Occurrence>),
    /// A class session the person marked as an exam or a quiz.
    Marked(Occurrence),
}

impl CourseSessions<'_> {
    /// Every row of the exam timetable this term has, and the class sessions
    /// marked as an exam or a quiz that show as one. A marked session that
    /// gives way to a timetable row of its course, or whose slot another
    /// state decides, is not among them (slotledger `kgtded`, `ftq4h5`).
    pub(crate) fn exams(&self) -> Result<Vec<ResolvedExam<'_>>, RuleError> {
        let mut exams = Vec::new();
        for exam in &self.published {
            exams.push(ResolvedExam::Published(exam, self.exam_session(exam)?));
        }
        for date in self.marked_exam_days() {
            for block in &self.resolved_on(&date)?.blocks {
                if block.kind == OccurrenceKind::Exam
                    && block.cancelled != Some(true)
                    && self.published_exam(&block.key).is_none()
                {
                    exams.push(ResolvedExam::Marked(block.clone()));
                }
            }
        }
        Ok(exams)
    }

    /// The session a row of the exam timetable resolves to, wherever the
    /// person's changes put it.
    pub(crate) fn exam_session(&self, exam: &ExamView) -> Result<Option<Occurrence>, RuleError> {
        let Some(course) = exam
            .course_id
            .as_deref()
            .filter(|_| published_block(exam).is_some())
        else {
            return Ok(None);
        };
        let dates = self.reach(course, None, parse_civil_date(&exam.date)?);
        let lessons = self.course_lessons(course, &dates, None)?;
        Ok(lessons
            .blocks
            .into_iter()
            .find(|block| block.key == exam.key))
    }
}
