//! Rows of the workspace document as their types (`workspace::contracts`), for
//! every rule that reads one. A type leaves out the fields a later version
//! added. The store puts them back on every write
//! (`merge::local_edit`), except in a changed item of a list nothing names, such
//! as a course's meetings, so a write changes the stored row and never writes a
//! type back.
use crate::error::RuleError;
use crate::workspace::contracts::{
    Assignment, Course, IntensiveSchedule, Membership, PersonalEvent, PlanItem, ScheduleChange,
    ScheduleOverride, SessionRecord,
};
use crate::workspace::records::{array, visible, visible_by_id};
use serde::de::DeserializeOwned;
use serde_json::Value;

/// A type of row, and the field of the document that lists it.
pub trait Row: DeserializeOwned + 'static {
    const FIELD: &'static str;
}

impl Row for Course {
    const FIELD: &'static str = "courses";
}
impl Row for Membership {
    const FIELD: &'static str = "memberships";
}
impl Row for PlanItem {
    const FIELD: &'static str = "planItems";
}
impl Row for PersonalEvent {
    const FIELD: &'static str = "events";
}
impl Row for IntensiveSchedule {
    const FIELD: &'static str = "intensiveSchedules";
}
impl Row for ScheduleOverride {
    const FIELD: &'static str = "scheduleOverrides";
}
impl Row for SessionRecord {
    const FIELD: &'static str = "sessionRecords";
}
/// A row of the same list, read without what the store keeps beside it.
impl Row for ScheduleChange {
    const FIELD: &'static str = ScheduleOverride::FIELD;
}
impl Row for Assignment {
    const FIELD: &'static str = "assignments";
}

/// The row as its type. One its type cannot hold is an error, never an absent
/// row: a write that took it for one would replace what is stored.
pub fn read<T: Row>(row: &Value) -> Result<T, RuleError> {
    T::deserialize(row).map_err(|error| RuleError::corrupt(format!("{}: {error}", T::FIELD)))
}

/// The visible row `id`, for a write or a form that edits it.
pub fn by_id<T: Row>(workspace: &Value, id: &str) -> Result<Option<T>, RuleError> {
    visible_by_id(workspace, T::FIELD, id).map(read).transpose()
}

/// The visible rows a screen shows, in the document's order. A row its type
/// cannot hold is left out, and `schedule_problems` reports it.
pub fn all<T: Row>(workspace: &Value) -> impl Iterator<Item = T> + '_ {
    array(workspace, T::FIELD)
        .iter()
        .filter(|row| visible(row))
        .filter_map(|row| read(row).ok())
}

/// The row `id` of [`all`].
pub fn shown<T: Row>(workspace: &Value, id: &str) -> Option<T> {
    by_id(workspace, id).ok().flatten()
}
