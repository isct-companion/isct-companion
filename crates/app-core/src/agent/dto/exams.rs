//! The exams and quizzes of a quarter.
use app_rules::schedule::exams;
use schemars::JsonSchema;
use serde::Serialize;

/// One exam or quiz of a quarter, from the unified exam list: the exam
/// timetable with the person's corrections, and the class sessions the
/// person marked as an exam or quiz. Entries without a course or a time are
/// kept; the calendar cannot place them, but they exist.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::agent) struct Exam {
    pub id: String,
    /// The exam's key; a marked session's key is the session's.
    pub key: String,
    /// exam, quiz, or class (a class the exam timetable lists in the exam
    /// period).
    pub kind: String,
    /// published (the exam timetable) or session (a marked class).
    pub origin: String,
    pub term: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub course_id: Option<String>,
    /// The course came from code matching, not from the person's link.
    pub(crate) auto_linked: bool,
    pub code: String,
    pub title: String,
    /// The date in effect, after the person's correction.
    pub date: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) start_time: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) end_time: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub periods: Option<[u8; 2]>,
    pub room: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// scheduled or cancelled.
    pub status: String,
    /// The published facts, before the person's corrections.
    pub source: ExamSchedule,
    /// Date, time, room or title differs from the published record.
    pub edited: bool,
    /// The person's mark (exam, quiz, cancelled, class), which outranks the
    /// published kind and status.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mark: Option<String>,
    /// The published record moved away from what the person corrected, or
    /// left the timetable.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conflict: Option<ExamConflict>,
}

impl From<exams::ExamView> for Exam {
    fn from(exam: exams::ExamView) -> Self {
        let exams::ExamView {
            id,
            key,
            kind,
            origin,
            term,
            course_id,
            auto_linked,
            code,
            title,
            date,
            start_time,
            end_time,
            periods,
            room: _,
            room_label,
            room_place: _,
            notes,
            color: _,
            status,
            source,
            edited,
            mark,
            conflict,
        } = exam;
        Self {
            id,
            key,
            kind,
            origin,
            term,
            course_id,
            auto_linked,
            code,
            title,
            date,
            start_time,
            end_time,
            periods,
            room: room_label,
            notes,
            status,
            source: source.into(),
            edited,
            mark,
            conflict: conflict.map(|conflict| {
                let exams::ExamConflict { base, removed } = conflict;
                ExamConflict { base: base.into(), removed }
            }),
        }
    }
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::agent) struct ExamSchedule {
    pub date: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) start_time: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) end_time: Option<String>,
    pub room: String,
}

impl From<exams::ExamSchedule> for ExamSchedule {
    fn from(schedule: exams::ExamSchedule) -> Self {
        let exams::ExamSchedule { date, start_time, end_time, room } = schedule;
        Self { date, start_time, end_time, room }
    }
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::agent) struct ExamConflict {
    /// The published facts when the person last corrected the exam.
    pub base: ExamSchedule,
    /// The exam timetable no longer lists this exam.
    pub removed: bool,
}
