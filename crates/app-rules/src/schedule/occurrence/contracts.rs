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

impl std::str::FromStr for SessionMark {
    type Err = crate::error::RuleError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        use serde::de::value::{Error, StrDeserializer};
        Self::deserialize(StrDeserializer::<Error>::new(value)).map_err(|_| {
            crate::error::RuleError::InvalidInput(
                "Mark a session as an exam, a quiz, cancelled or a normal class.".into(),
            )
        })
    }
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
    /// The person's note on the course (`SetTimetableNote`), shown under the
    /// room; both courses' on a shared 演習・実験 block.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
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
    /// A planned class the person keeps as a candidate: drawn fainter, and
    /// it makes no clash (`course_scope::PlanState::Candidate`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate: Option<bool>,
    /// A class the person attends without registering it: a real class, so
    /// not `planned`, but it earns no credit (`PlanState::Attending`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attending: Option<bool>,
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

/// A change of the person's to a class session that waits for them
/// (slotledger `xk9bq6`, `ftq4h5`): the published lesson it was made on is
/// gone or ambiguous, its move lands on a session that takes place, or the
/// school changed a field the person had set. The record stays as it is
/// until they decide (`WorkspaceIntent::DecideSession`); nothing is moved
/// onto another lesson for them.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionReview {
    /// Names the change for a decision.
    pub id: String,
    /// Changes whenever anything shown here does; a decision sends it back
    /// and is refused once it is stale.
    pub version: String,
    pub course_id: String,
    pub title: String,
    pub issue: SessionIssue,
    /// Each field that waits, for `fields`: its value then, the person's,
    /// and the school's now.
    pub fields: Vec<FieldReview>,
    /// The lesson as the person changed it, where they changed it.
    pub changed: ReviewLesson,
    /// The published lesson there now, if any.
    pub current: Option<ReviewLesson>,
    /// The lessons on either side when the person made the change.
    pub before: Option<ReviewLesson>,
    pub after: Option<ReviewLesson>,
    /// The lessons the change may belong to now, for `attach`.
    pub candidates: Vec<ReviewLesson>,
    /// The one of `candidates` nearest to where the change was, when one is.
    pub suggested: Option<ReviewLesson>,
}

/// Why a change waits for the person.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum SessionIssue {
    /// The school changed a field the person had set.
    Fields,
    /// The published lesson the change was made on is gone.
    Missing,
    /// More than one change, or more than one lesson, claims it.
    Ambiguous,
    /// It is moved onto a session of the course that takes place.
    Occupied,
}

/// One field that waits: as written when the person changed it, as they
/// set it, and as the school has it now; absent where there is none.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FieldReview {
    pub field: SessionField,
    pub base: Option<String>,
    pub mine: Option<String>,
    pub current: Option<String>,
}

/// A field of a class session the person can set and the school publishes.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum SessionField {
    When,
    Room,
    Mark,
    Title,
    Exam,
}

/// A lesson as a review shows it.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ReviewLesson {
    pub date: String,
    pub start_time: String,
    pub end_time: String,
    pub room: Option<String>,
    pub mark: SessionMark,
}

/// What the person decides about a change that waits
/// (`WorkspaceIntent::DecideSession`).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum SessionDecision {
    /// The school's value of `field` stands; the person's goes.
    Follow { field: SessionField },
    /// The person's value of `field` stands over the school's of now.
    Keep { field: SessionField },
    /// The change belongs to this one of the review's `candidates`.
    Attach {
        date: String,
        start_time: String,
        end_time: String,
    },
    /// The changed lesson becomes one of the person's own.
    Personal,
    /// The change goes.
    Discard,
}
