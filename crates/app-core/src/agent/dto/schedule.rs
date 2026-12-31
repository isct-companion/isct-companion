//! What is held on a date: classes, exams, events and the school's calendar.
use super::{all, wire_name, Text};
use app_rules::{
    schedule::{
        alternation,
        calendar::CalendarState,
        occurrence::{self, problems},
    },
    views::timetable,
    workspace::contracts,
};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

/// A date's school-calendar state: a personal exception, or a holiday,
/// no-class, break or replacement day.
#[derive(Clone, Debug, Default, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub(in crate::agent) struct CalendarDay {
    pub date: String,
    #[serde(rename = "type")]
    pub(crate) day_type: String,
    /// Plain text, or `{ja, en}`.
    pub label: Value,
    /// The weekday whose timetable runs, 1 = Monday.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) replacement_day: Option<u8>,
}

impl From<&CalendarState> for CalendarDay {
    fn from(state: &CalendarState) -> Self {
        Self {
            date: state.date().to_owned(),
            day_type: state.day_type().to_owned(),
            label: state.label().into(),
            replacement_day: state.replacement_day(),
        }
    }
}

/// An entry of the school's important-dates list covering a date.
#[derive(Clone, Debug, Default, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub(in crate::agent) struct ImportantDate {
    pub(crate) start_date: String,
    pub(crate) end_date: String,
    pub label: Text,
    pub(crate) category: String,
}

impl From<&contracts::ImportantDate> for ImportantDate {
    fn from(date: &contracts::ImportantDate) -> Self {
        Self {
            start_date: date.start_date.clone(),
            end_date: date.end_date.clone(),
            label: (&date.label).into(),
            category: date.category.clone(),
        }
    }
}

/// One date as Core computes it for the app's calendar, with every personal
/// change applied: marks, cancellations, moved or edited classes, published
/// exams, holidays and replacement days.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::agent) struct Day {
    pub date: String,
    /// The weekly class pattern stops on this date (holiday, break, outside
    /// teaching weeks) and no class or exam is held. Personal events may
    /// still fall on it.
    pub(crate) no_classes: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) calendar_notice: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calendar: Option<CalendarDay>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) important_dates: Vec<ImportantDate>,
    pub occurrences: Vec<Occurrence>,
}

impl From<timetable::DatedAgenda> for Day {
    fn from(agenda: timetable::DatedAgenda) -> Self {
        let timetable::DatedAgenda {
            date,
            occurrences,
            calendar_state,
            important_dates,
            no_classes,
            calendar_notice,
            exam_period: _,
        } = agenda;
        Self {
            date,
            no_classes,
            calendar_notice,
            calendar: calendar_state.as_ref().map(CalendarDay::from),
            important_dates: all(important_dates.iter().map(|date| &date.row)),
            occurrences: occurrences.into_iter().map(Occurrence::from).collect(),
        }
    }
}

/// One class, exam or personal event on one date.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::agent) struct Occurrence {
    /// This one session: stable across reads, and the key personal marks use.
    pub key: String,
    /// The course, personal event or exam record it comes from.
    pub id: String,
    /// course, exam (a published exam, or a class the person marked as an
    /// exam or quiz) or event (a weekly personal event).
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub course_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub term_id: Option<String>,
    pub date: String,
    pub title: String,
    /// The course code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    pub room: String,
    /// HH:MM, Japan time.
    pub(crate) start_time: String,
    pub(crate) end_time: String,
    /// Set when it ends on a later date than `date`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) end_date: Option<String>,
    /// Cancelled (休講) by the school or the person; kept so it can be
    /// explained, but it is not held.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cancelled: bool,
    /// An exam block the person marked as a quiz (小テスト).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) quiz: bool,
    /// The person changed its date, time or room.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) overridden: bool,
    /// The published exam changed after the person corrected it, or left the
    /// exam timetable; the person's values stay until they choose.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) source_changed: bool,
    /// The course's usual rooms when this exam needs a location notice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usual_room: Option<String>,
    /// A course only planned for its quarter, with no registration there.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) planned: bool,
    /// It overlaps another class or exam.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub conflict: bool,
    /// The keys of what it overlaps.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) conflict_with: Vec<String>,
    /// 物理学演習・実験, which meets in turns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) alternation: Option<Alternation>,
}

impl From<occurrence::Occurrence> for Occurrence {
    fn from(occurrence: occurrence::Occurrence) -> Self {
        // Every field is named, so a field Core adds stops the build until
        // it is shown here or left out on purpose.
        let occurrence::Occurrence {
            key,
            id,
            kind,
            course_id,
            term_id,
            date,
            title,
            subtitle,
            room: _,
            room_label,
            room_place: _,
            start_time,
            end_time,
            end_date,
            color: _,
            conflict,
            dim: _,
            cancelled,
            periods: _,
            conflict_with,
            overridden,
            alternation,
            planned,
            quiz,
            source_changed,
            usual_room,
            grid: _,
            mark: _,
            room_editable: _,
        } = occurrence;
        Self {
            key,
            id,
            kind: wire_name(&kind),
            course_id,
            term_id,
            date,
            title,
            code: subtitle,
            room: room_label,
            start_time,
            end_time,
            end_date,
            cancelled: cancelled == Some(true),
            quiz: quiz == Some(true),
            overridden: overridden == Some(true),
            source_changed: source_changed == Some(true),
            usual_room,
            planned: planned == Some(true),
            conflict: conflict == Some(true),
            conflict_with: conflict_with.unwrap_or_default(),
            alternation: alternation.map(Alternation::from),
        }
    }
}

/// The turns of a 物理学演習・実験 class on one date.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::agent) struct Alternation {
    /// Who meets on this date: red, white or all.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    /// Isct-Data publishes this class's sessions.
    pub scheduled: bool,
    /// The person's group, red or white, once chosen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// orientation, exercise, lab, exam or no-class.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// The published session number, such as "3Q-1".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    /// The 演習 and 実験 sharing this block, exercise first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) pair: Vec<PairedCourse>,
}

impl From<alternation::Alternation> for Alternation {
    fn from(alternation: alternation::Alternation) -> Self {
        let alternation::Alternation {
            turn,
            scheduled,
            group,
            session,
            number,
            pair,
        } = alternation;
        Self {
            turn: turn.as_ref().map(wire_name),
            scheduled,
            group: group.as_ref().map(wire_name),
            session,
            number,
            pair: pair
                .unwrap_or_default()
                .into_iter()
                .map(PairedCourse::from)
                .collect(),
        }
    }
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::agent) struct PairedCourse {
    pub course_id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    pub room: String,
    /// This course's own meeting, which may be shorter than the block.
    pub(crate) start_time: String,
    pub(crate) end_time: String,
}

impl From<alternation::PairedCourse> for PairedCourse {
    fn from(course: alternation::PairedCourse) -> Self {
        let alternation::PairedCourse {
            course_id,
            title,
            code,
            room_label,
            color: _,
            start_time,
            end_time,
        } = course;
        Self {
            course_id,
            title,
            code,
            room: room_label,
            start_time,
            end_time,
        }
    }
}

/// A stored plan or override Core could not apply. The rest of the schedule
/// is computed without it, so an answer with problems is still complete for
/// everything else.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::agent) struct ScheduleProblem {
    /// assignment, course, courseMeeting, event, intensiveSchedule, placement
    /// or scheduleOverride.
    pub kind: String,
    pub id: String,
    pub title: String,
    pub message: String,
}

impl From<problems::ScheduleProblem> for ScheduleProblem {
    fn from(problem: problems::ScheduleProblem) -> Self {
        let problems::ScheduleProblem { kind, id, title, message } = problem;
        Self {
            kind: wire_name(&kind),
            id,
            title,
            message,
        }
    }
}
