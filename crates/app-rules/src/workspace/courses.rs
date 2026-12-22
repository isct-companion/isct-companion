//! Courses of the workspace document as their type, for every rule that reads
//! one. A stored row may hold fields a later version added, which the type
//! leaves out: a write changes the row itself, never a course written back.
use crate::error::RuleError;
use crate::rooms::{RoomText, Rooms};
use crate::workspace::contracts::{Course, Meeting, MeetingRoomOverride, SourceProvider};
use crate::workspace::records::visible_by_id;
use serde::Deserialize;
use serde_json::Value;

/// None for a row that is no course, which nothing can place or show;
/// `schedule_problems` reports it.
pub fn read(row: &Value) -> Option<Course> {
    Course::deserialize(row).ok()
}

pub fn course(workspace: &Value, id: &str) -> Option<Course> {
    visible_by_id(workspace, "courses", id).and_then(read)
}

impl Course {
    /// The person's own course, which no school publishes.
    pub(crate) fn is_own(&self) -> bool {
        matches!(self.source.provider, SourceProvider::Manual)
    }

    /// How a room of `course` shows: the person typed those of their own
    /// courses, the school printed every other.
    pub(crate) fn room(&self, rooms: &Rooms, raw: &str) -> RoomText {
        if self.is_own() {
            RoomText::typed(raw)
        } else {
            rooms.printed(raw)
        }
    }

    /// The class dates the person added (`AddClassDate`).
    pub fn extra_classes(&self) -> &[String] {
        let overrides = self.overrides.as_ref();
        overrides
            .and_then(|overrides| overrides.extra_classes.as_deref())
            .unwrap_or_default()
    }

    /// The person's rooms for weekly slots of a school course.
    pub(crate) fn room_overrides(&self) -> &[MeetingRoomOverride] {
        let overrides = self.overrides.as_ref();
        overrides
            .and_then(|overrides| overrides.rooms.as_deref())
            .unwrap_or_default()
    }
}

impl Meeting {
    /// The first and last period, which follow one another; none for a
    /// meeting with a clock of its own.
    pub(crate) fn period_range(&self) -> Result<Option<[u8; 2]>, RuleError> {
        let (Some(first), Some(last)) = (self.periods.first(), self.periods.last()) else {
            return Ok(None);
        };
        let unbroken = self
            .periods
            .windows(2)
            .all(|pair| pair[1] == pair[0].saturating_add(1));
        if !unbroken {
            return Err(RuleError::InvalidInput(
                "Meeting periods must be a contiguous ascending range.".into(),
            ));
        }
        Ok(Some([*first, *last]))
    }

    /// The school's room, whoever's room the meeting shows.
    pub(crate) fn school_room(&self) -> &str {
        self.school_room.as_deref().unwrap_or(&self.room)
    }
}
