//! What the person changed about single class sessions and exams, in the form of
//! today and in the old one.
use super::{Named, OrNewer, SyncMeta};
use crate::error::RuleError;
use crate::workspace::dates::parse_civil_date;
use crate::workspace::fields::FieldTimes;
use crate::workspace::periods::validate_period_range;
use crate::workspace::session_mark::SessionMark;
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(feature = "ts")]
use ts_rs::TS;

named!(
    /// What a stored change is of: a class session, or an exam of the timetable.
    TargetKind {
        Course = "course",
        Exam = "exam",
    }
);

contract!(ScheduleOverride {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub change: ScheduleChange,
});

// One record of the person's class-session changes (slotledger `ftq4h5`): its
// course, the lesson it changes and what of it. The values are the session
// rules' (`schedule::session_diff`), which read and check them.
contract!(SessionRecord {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    pub course_id: String,
    #[cfg_attr(feature = "ts", ts(type = "unknown"))] pub target: Value,
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(skip))] pub change: SessionChange,
    // The lessons the conversion of the old format placed the record on.
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(skip))] pub placed: Option<Vec<String>>,
    // When each field was written, which the session rules read.
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(skip))] pub history: Option<FieldTimes>,
});

/// A session record's change by its fields, those of `session_diff::Delta`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nearby: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presence: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exam: Option<Value>,
}

// What the person changed about one class session or exam. Rules read this
// alone, so a change still being drafted reads like a stored one.
contract!(#[derive(Default)] ScheduleChange {
    pub target_key: String,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional, type = "\"course\" | \"exam\""))] pub target_kind: Option<OrNewer<TargetKind>>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub course_id: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub periods: Option<(u8, u8)>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub start_time: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub end_time: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub room: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub title: Option<String>,
    pub hidden: bool,
    /// The user's call on what this session is: an exam, a quiz (小テスト),
    /// a cancelled class (休講) or a class that runs. It outranks every
    /// published source.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional, type = "\"exam\" | \"quiz\" | \"cancelled\" | \"class\""))] pub mark: Option<OrNewer<SessionMark>>,
    /// On an exam correction: the published facts it was made against.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub base: Option<ExamBase>,
    /// On a session marked as an exam or quiz: where and when the exam
    /// takes place, kept apart from the class's own corrections above so
    /// removing the mark leaves the class as it was.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub exam: Option<SessionExam>,
});

contract!(SessionExam {
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub date: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub start_time: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub end_time: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub room: Option<String>,
});

// The published exam a correction was made against: its schedule then, to
// tell a later timetable change apart, and who the exam is, to follow it
// when the timetable renames its row or to show it when the row is gone.
contract!(ExamBase {
    pub date: String,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub start_time: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub end_time: Option<String>,
    pub room: String, pub term: String, pub code: String,
    #[cfg_attr(feature = "ts", ts(type = "\"exam\" | \"class\""))] pub kind: String,
    pub title: String,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub course_id: Option<String>,
});

impl ScheduleChange {
    /// The mark, where this version knows it.
    pub(crate) fn known_mark(&self) -> Option<SessionMark> {
        self.mark.as_ref()?.known()
    }

    /// Corrections must remain usable by agendas and notification planning.
    pub fn validate(&self) -> Result<(), RuleError> {
        self.periods
            .map(|(first, last)| validate_period_range([first, last]))
            .transpose()?;
        Self::validate_schedule(&self.date, &self.start_time, &self.end_time)?;
        self.exam.as_ref().map_or(Ok(()), |exam| {
            Self::validate_schedule(&exam.date, &exam.start_time, &exam.end_time)
        })
    }

    /// The day and times of a class session or an exam, and those an exam
    /// marked on a class keeps apart (`SessionExam`).
    fn validate_schedule(
        date: &Option<String>,
        start: &Option<String>,
        end: &Option<String>,
    ) -> Result<(), RuleError> {
        if let Some(date) = date {
            parse_civil_date(date)?;
        }
        for clock in [start, end].into_iter().flatten() {
            if chrono::NaiveTime::parse_from_str(clock, "%H:%M")
                .ok()
                .is_none_or(|value| value.format("%H:%M").to_string() != *clock)
            {
                return Err(RuleError::InvalidInput("Choose a valid time in HH:MM format.".into()));
            }
        }
        if start
            .as_ref()
            .zip(end.as_ref())
            .is_some_and(|(start, end)| start >= end)
        {
            return Err(RuleError::InvalidInput(
                "Exam end time must be after its start time.".into(),
            ));
        }
        Ok(())
    }
}
