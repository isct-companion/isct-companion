//! Rows of the workspace document as their types (`workspace::contracts`), for
//! every rule that reads one. A type leaves out the fields a later version
//! added. The store puts them back on every write
//! (`merge::local_edit`), except in the items of a list nothing names, such as
//! a course's meetings, so a write changes the stored row and never writes a
//! type back.
use crate::workspace::contracts::{
    Assignment, Course, IntensiveSchedule, Membership, PersonalEvent, PlanItem, ScheduleOverride,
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
impl Row for Assignment {
    const FIELD: &'static str = "assignments";
}

/// None for a row its type cannot hold, which nothing can place or show;
/// `schedule_problems` reports it.
pub fn read<T: Row>(row: &Value) -> Option<T> {
    T::deserialize(row).ok()
}

/// The visible rows, in the document's order.
pub fn all<T: Row>(workspace: &Value) -> impl Iterator<Item = T> + '_ {
    array(workspace, T::FIELD)
        .iter()
        .filter(|row| visible(row))
        .filter_map(read)
}

pub fn by_id<T: Row>(workspace: &Value, id: &str) -> Option<T> {
    visible_by_id(workspace, T::FIELD, id).and_then(read)
}
