//! What an occurrence is as the shells see it: one class, exam or weekly event
//! on one date.
use crate::schedule::alternation::Alternation;
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum OccurrenceKind {
    Course,
    Event,
    Exam,
}

/// What one session is, as `MarkSession` sets it: a normal class, an exam, a
/// quiz (小テスト) or cancelled (休講).
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum SessionMark {
    Class,
    Exam,
    Quiz,
    Cancelled,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct Occurrence {
    pub key: String,
    pub id: String,
    pub kind: OccurrenceKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub course_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub term_id: Option<String>,
    pub date: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    /// The rooms as the school prints them or the person typed them, which
    /// edit forms hold and the map opens with.
    pub room: String,
    /// The rooms as they are shown (`crate::rooms`).
    pub room_label: String,
    /// The building, the room's name and the school's own text, for a view
    /// of this one block.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room_place: Option<String>,
    pub start_time: String,
    pub end_time: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_date: Option<String>,
    pub color: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conflict: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dim: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cancelled: Option<bool>,
    /// The teaching periods a published exam spans, when the exam timetable
    /// lists them. Shells word them with `format.periodsRange`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub periods: Option<[u8; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conflict_with: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overridden: Option<bool>,
    /// Set on 物理学演習・実験 blocks, which meet every other week.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alternation: Option<Alternation>,
    /// A class or exam of a course only planned for the block's quarter: no
    /// membership there, so it is drawn as an outline. Judged against the
    /// block's own quarter, so a range across quarters reads each correctly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned: Option<bool>,
    /// An exam block the user marked as a quiz (小テスト) held in class.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quiz: Option<bool>,
    /// The school changed an exam or a class's room after the person set
    /// their own, or the exam left the exam timetable; the block keeps the
    /// person's values until they choose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_changed: Option<bool>,
    /// The course's usual rooms as shown, joined by ` / `, when an exam from the
    /// exam timetable takes place elsewhere. Absent on planned or cancelled
    /// blocks. The block's `room_label` gives the actual exam rooms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usual_room: Option<String>,
    /// Where the block sits on the period grid, when that differs from its
    /// own times or it shares the time with another block.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid: Option<GridSlot>,
    /// The person can set this class's room (`WorkspaceQuery::ClassRoom`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room_editable: Option<bool>,
    /// The session's current mark, for the menu that changes it; none on a
    /// block the person cannot mark: an event, or a planned course's session
    /// that has no mark to clear (it has no sessions of its own yet).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<SessionMark>,
}

/// A timetable block's place on the period grid. A block whose times fall
/// inside periods (an exam at 09:30–10:20) fills the periods it touches, and
/// blocks that overlap sit side by side; the block keeps its own times for
/// its label.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct GridSlot {
    pub start_time: String,
    pub end_time: String,
    /// The block's column among the blocks it overlaps, from 0 on the left.
    pub lane: u8,
    /// How many columns the overlapping blocks share; 1 when it is alone.
    pub lanes: u8,
}

/// One course's own time and room in a block.
pub(crate) struct CourseSlot<'a> {
    pub(crate) course_id: &'a str,
    pub(crate) start_time: &'a str,
    pub(crate) end_time: &'a str,
    pub(crate) room_label: &'a str,
}

impl Occurrence {
    /// A teaching session which still takes place, including exams.
    pub(crate) fn is_active_class(&self) -> bool {
        matches!(self.kind, OccurrenceKind::Course | OccurrenceKind::Exam)
            && self.cancelled != Some(true)
    }

    /// Each course keeps its own time and room in a shared 演習・実験 block.
    pub(crate) fn course_slots(&self) -> impl Iterator<Item = CourseSlot<'_>> {
        let pair = self
            .alternation
            .as_ref()
            .and_then(|row| row.pair.as_deref())
            .unwrap_or_default();
        self.course_id
            .as_deref()
            .filter(|_| pair.is_empty())
            .map(|course_id| CourseSlot {
                course_id,
                start_time: &self.start_time,
                end_time: &self.end_time,
                room_label: &self.room_label,
            })
            .into_iter()
            .chain(pair.iter().map(|course| CourseSlot {
                course_id: &course.course_id,
                start_time: &course.start_time,
                end_time: &course.end_time,
                room_label: &course.room_label,
            }))
    }

    pub(crate) fn course_ids(&self) -> impl Iterator<Item = &str> {
        self.course_slots().map(|slot| slot.course_id)
    }
}

/// One date an intensive course meets on.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ScheduleIntensiveDay {
    pub date: String,
    pub periods: [u8; 2],
}
