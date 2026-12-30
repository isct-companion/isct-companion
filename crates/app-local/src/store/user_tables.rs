//! The tables generated from the person's document, whose columns are their
//! struct's fields, and the JSON rows the callers that are not typed yet still
//! take of them. `scheduled_tasks`, which no document holds, keeps its rows as
//! JSON in `value`.
use super::record::{record, select, upsert, Record};
use super::*;
use app_rules::workspace::contracts::{
    AssignmentMark, CalendarException, Course, CourseOverride, IntensiveSchedule, Membership,
    PersonalEvent, PlanItem, ScheduleChange, ScheduleOverride, SessionChange, SessionRecord,
    Subscription, SyncMeta,
};
use app_rules::workspace::versions::canonical_numbers;
use serde::{de::DeserializeOwned, Serialize};

record!(SyncMeta {
    edit_version: skip,
    id,
    rev,
    updated_at,
    updated_by,
    deleted_at,
});

record!(Course in "manual_courses" {
    meta: flatten,
    kind,
    term_id,
    source_key,
    offering_id,
    names: json_or_null,
    lms_course_id,
    code,
    title,
    instructor,
    credits,
    credit_split: json,
    instruction_language: text,
    color,
    meetings: json,
    source: json,
    overrides: skip,
    url,
    last_seen_at,
    missing_since,
});

record!(Membership in "manual_memberships" {
    meta: flatten,
    kind,
    term_id,
    course_id,
    status,
    evidence: json,
    source_key,
    last_seen_at,
    missing_since,
});

record!(PlanItem in "plan_items" {
    meta: flatten,
    kind,
    term_id,
    offering_id,
    course_id,
    state,
});

record!(PersonalEvent in "personal_events" {
    meta: flatten,
    kind,
    term_id,
    title,
    room,
    days: json,
    start_time,
    end_time,
    color,
});

record!(CalendarException in "calendar_exceptions" {
    meta: flatten,
    date,
    exception_type,
    replacement_day,
    label,
});

record!(AssignmentMark in "assignment_marks" {
    meta: flatten,
    source_key,
    assignment_id,
    hidden,
    pinned,
    completed_at,
});

record!(IntensiveSchedule in "intensive_schedules" {
    meta: flatten,
    course_id,
    from,
    to,
    periods: json,
    days: json_or_null,
    room,
});

record!(Subscription in "subscriptions" {
    meta: flatten,
    url,
    kind,
    enabled,
});

record!(ScheduleChange {
    target_key,
    target_kind,
    course_id,
    date,
    periods: json_or_null,
    start_time,
    end_time,
    room,
    title,
    hidden,
    mark,
    base: json_or_null,
    exam: json_or_null,
});

record!(ScheduleOverride in "schedule_overrides" { meta: flatten, change: flatten });

record!(SessionChange {
    nearby: json_or_null,
    presence: json_or_null,
    when: json_or_null,
    room: json_or_null,
    mark: json_or_null,
    title: json_or_null,
    exam: json_or_null,
});

record!(SessionRecord in "session_records" {
    meta: flatten,
    course_id,
    target: json,
    change: flatten,
    placed: json_or_null,
    history: json_or_null,
});

record!(CourseOverride in "course_overrides" {
    meta: flatten,
    source_key,
    course_id,
    title,
    instructor,
    color,
    lesson_log: json_or_null,
    extra_classes: json_or_null,
    rooms: json_or_null,
});

/// What callers that hold a table's name and JSON rows do with its struct.
pub(super) struct UserTable {
    pub name: &'static str,
    #[cfg(test)]
    pub columns: fn() -> Vec<record::Column>,
    /// Every row, or the one with this id, ordered by id.
    pub rows: fn(&Connection, Option<&str>) -> Result<Vec<Value>, DataError>,
    /// A row as [`Self::rows`] would give it back, without the fields this
    /// version does not know or store.
    pub known: fn(&Value) -> Result<Value, DataError>,
    pub save: fn(&Transaction<'_>, &Value) -> Result<(), DataError>,
}

pub(super) const USER_TABLES: &[UserTable] = &[
    user_table::<Course>(),
    user_table::<Membership>(),
    user_table::<PlanItem>(),
    user_table::<PersonalEvent>(),
    user_table::<CalendarException>(),
    user_table::<AssignmentMark>(),
    user_table::<IntensiveSchedule>(),
    user_table::<Subscription>(),
    user_table::<ScheduleOverride>(),
    user_table::<SessionRecord>(),
    user_table::<CourseOverride>(),
];

pub(super) fn find(table: &str) -> Option<&'static UserTable> {
    USER_TABLES.iter().find(|known| known.name == table)
}

const fn user_table<R: Record + Serialize + DeserializeOwned>() -> UserTable {
    UserTable {
        name: R::TABLE,
        #[cfg(test)]
        columns: record::columns::<R>,
        rows: |connection, id| select::<R>(connection, id)?.iter().map(to_row).collect(),
        known: |row| to_row(&from_row::<R>(row)?),
        save: |transaction, row| Ok(upsert(transaction, &from_row::<R>(row)?)?),
    }
}

fn from_row<R: Record + DeserializeOwned>(row: &Value) -> Result<R, DataError> {
    let mut record: R = serde_json::from_value(row.clone())
        .map_err(|error| format!("{} validation failed: {error}", R::TABLE))?;
    record.clear_skipped();
    Ok(record)
}

fn to_row(record: &impl Serialize) -> Result<Value, DataError> {
    let mut row = serde_json::to_value(record)?;
    normalize_optional_nulls(&mut row);
    // The document writes 2, not 2.0: an edit compares the two.
    canonical_numbers(&mut row);
    Ok(row)
}

#[cfg(test)]
#[path = "../tests/data__user_tables.rs"]
mod tests;
