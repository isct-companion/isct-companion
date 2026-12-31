//! What an exam is, as the pages, agendas and reminders read it.
use crate::error::RuleError;
use crate::rooms::Rooms;
use crate::workspace::dates::{at, start_of_next_day};
use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ExamView {
    pub id: String,
    pub key: String,
    /// `exam`, `quiz` (小テスト, only by the user's mark), or `class` for a
    /// class the exam timetable lists in the exam period. A class enters
    /// agendas as a class, not as an exam.
    #[cfg_attr(feature = "ts", ts(type = "\"exam\" | \"quiz\" | \"class\""))]
    pub kind: String,
    /// `published` for a row of the exam timetable, `session` for a class
    /// session the user marked as an exam or quiz; its key is the session's.
    #[cfg_attr(feature = "ts", ts(type = "\"published\" | \"session\""))]
    pub origin: String,
    pub term: String,
    pub course_id: Option<String>,
    /// The course came from code matching, not from a personal link.
    pub auto_linked: bool,
    pub code: String,
    pub title: String,
    pub date: String,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub periods: Option<[u8; 2]>,
    /// The exam timetable's text or the person's, which the form edits.
    pub room: String,
    /// As shown (`Occurrence::room_label`).
    pub room_label: String,
    /// The building, the room's name and the school's own text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub room_place: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub notes: Option<String>,
    pub color: String,
    pub status: String,
    /// Published facts before personal corrections.
    pub source: ExamSchedule,
    /// Date, time, room or title differs from the published record.
    pub edited: bool,
    /// The user's mark, which outranks the published kind and status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(
        feature = "ts",
        ts(optional, type = "\"exam\" | \"quiz\" | \"cancelled\" | \"class\"")
    )]
    pub mark: Option<String>,
    /// The published record moved away from what the user corrected, or left
    /// the timetable. The view keeps the user's values until they choose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub conflict: Option<ExamConflict>,
}

impl ExamView {
    /// Over at `now`: past its end time, or, with no time, past its day. A
    /// date or time Core cannot read never counts as over.
    pub(crate) fn ended(&self, now: DateTime<FixedOffset>) -> bool {
        self.end_at().is_ok_and(|end| end <= now)
    }

    /// Shows the exam as `mark`, a session's state.
    pub(super) fn set_state(&mut self, mark: &str) {
        match mark {
            "cancelled" => self.status = "cancelled".into(),
            "exam" | "quiz" | "class" => {
                self.kind = mark.into();
                self.status = "scheduled".into();
            }
            _ => {}
        }
    }

    /// Whether its date, time or room is not the published one.
    pub(super) fn differs_from_source(&self, rooms: &Rooms) -> bool {
        self.date != self.source.date
            || self.start_time != self.source.start_time
            || self.end_time != self.source.end_time
            || !rooms.table().same(&self.room, &self.source.room)
    }

    /// Its end time, or with no time the start of the next day.
    pub(crate) fn end_at(&self) -> Result<DateTime<FixedOffset>, RuleError> {
        match self.end_time.as_deref() {
            Some(end) => at(&self.date, end),
            None => start_of_next_day(&self.date),
        }
    }

    /// The course whose weekly sessions this timetable row replaces on its
    /// date: a scheduled row an agenda can draw.
    pub(crate) fn replaced_course(&self) -> Option<&str> {
        (self.origin == "published"
            && self.status == "scheduled"
            && self.start_time.is_some()
            && self.end_time.is_some())
        .then_some(self.course_id.as_deref())
        .flatten()
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ExamSchedule {
    pub date: String,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub room: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ExamConflict {
    /// The published facts when the user last corrected the exam. `source`
    /// on the view holds the published facts now.
    pub base: ExamSchedule,
    /// The exam timetable no longer lists this exam.
    pub removed: bool,
}
