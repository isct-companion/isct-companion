//! The person's tables, whose columns are their struct's fields: those generated
//! from the document, and `scheduled_tasks`, which no document holds.
use super::record::{record, select, Record};
use super::record_json::{from_row, to_row};
use super::{course_keys, user_document, DataError};
use app_rules::error::RuleError;
use app_rules::schedule::session_diff;
use app_rules::workspace::contracts::{
    AssignmentMark, CalendarException, Course, CourseOverride, CreditSplit, IntensiveSchedule,
    Membership, PersonalEvent, PlanItem, ScheduleChange, ScheduleOverride, ScheduledTask,
    SessionChange, SessionRecord, Subscription, SyncMeta,
};
use app_rules::workspace::course_ids;
use app_rules::workspace::rows::Stored;
use automerge::AutoCommit;
use rusqlite::{Connection, Transaction};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

record!(SyncMeta {
    edit_version: skip,
    id,
    rev,
    updated_at,
    updated_by,
    deleted_at,
});

record!(CreditSplit {
    lecture as "lecture_credits",
    exercise as "exercise_credits",
    lab as "lab_credits",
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
    credit_split: flatten,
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
    status: text,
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
    state: text,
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
    exception_type: text,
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
    target_kind: text_or_null,
    course_id,
    date,
    periods: json_or_null,
    start_time,
    end_time,
    room,
    title,
    hidden,
    mark: text_or_null,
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

record!(ScheduledTask in "scheduled_tasks" {
    meta: flatten,
    name,
    action,
    hook_id,
    schedule,
    enabled,
    last_occurrence_at,
    last_run_at,
    last_result,
});

/// A record of the person's.
pub trait UserRecord:
    Record + Stored + Clone + PartialEq + Serialize + DeserializeOwned + 'static
{
    /// Whether the person's document holds it, which syncs. What only this
    /// device has is in its table alone.
    const SYNCED: bool = true;

    /// What keeps it from being saved here, beyond its shape.
    fn check(&self) -> Result<(), RuleError> {
        Ok(())
    }

    /// Whether the rules can read one another device stored.
    fn is_usable(&self) -> bool {
        true
    }

    /// The id it goes by on this device: its own, or a new one.
    fn local_id(&self, _transaction: &Transaction<'_>) -> Result<String, DataError> {
        Ok(self
            .given_id()
            .unwrap_or_else(|| Uuid::now_v7().to_string()))
    }

    /// The id the caller names it by, if any.
    fn given_id(&self) -> Option<String> {
        Some(self.meta().id.clone()).filter(|id| !id.is_empty())
    }
}

impl UserRecord for Course {
    fn is_usable(&self) -> bool {
        self.lms_course_id
            .is_none_or(|id| i64::try_from(id).is_ok())
    }

    fn check(&self) -> Result<(), RuleError> {
        Self::check(self)
    }

    /// A course is known everywhere by its offering, or by its own id
    /// (`course_keys`). A catalog description is input to a plan, not a course.
    fn local_id(&self, transaction: &Transaction<'_>) -> Result<String, DataError> {
        let given = self.given_id();
        let new = || given.clone().unwrap_or_else(|| Uuid::now_v7().to_string());
        if self.is_description() {
            return Ok(new());
        }

        let id = match self.offering_key() {
            Some(key) => course_keys::resolve_or(transaction, &[key], given.as_deref())?,
            None => new(),
        };
        course_keys::resolve_or(transaction, &[course_ids::manual_key(&id)], Some(&id))?;
        Ok(id)
    }
}

impl UserRecord for PersonalEvent {
    fn check(&self) -> Result<(), RuleError> {
        Self::check(self)
    }
}

impl UserRecord for IntensiveSchedule {
    fn check(&self) -> Result<(), RuleError> {
        Self::check(self)
    }
}

impl UserRecord for ScheduleOverride {
    fn check(&self) -> Result<(), RuleError> {
        Self::check(self)
    }
}

impl UserRecord for SessionRecord {
    /// A session record the person's layer could not read is refused here
    /// rather than dropped by every read (slotledger `ftq4h5`).
    fn check(&self) -> Result<(), RuleError> {
        Self::check(self)?;
        session_diff::check_record(self)
    }

    fn is_usable(&self) -> bool {
        self.is_deleted() || session_diff::check_record(self).is_ok()
    }
}

impl UserRecord for ScheduledTask {
    const SYNCED: bool = false;
}

impl UserRecord for Membership {}
impl UserRecord for PlanItem {}
impl UserRecord for CalendarException {}
impl UserRecord for AssignmentMark {}
impl UserRecord for Subscription {}
impl UserRecord for CourseOverride {}

/// Every record of the person's, deleted ones included.
pub(super) fn all<R: UserRecord>(connection: &Connection) -> Result<Vec<R>, DataError> {
    Ok(select(connection, "ORDER BY t.id", [])?)
}

/// [`all`], each with the version a form that edits it starts from: the
/// persisted columns of the same read. It never enters a stored record or a
/// backup.
pub(super) fn editable<R: UserRecord>(connection: &Connection) -> Result<Vec<R>, DataError> {
    let mut records = all::<R>(connection)?;
    for record in &mut records {
        let meta = record.meta_mut();
        let SyncMeta {
            id,
            rev,
            updated_at,
            updated_by,
            deleted_at,
            ..
        } = &*meta;
        let version = json!([id, rev, updated_at, updated_by, deleted_at]).to_string();
        meta.edit_version = Some(version);
    }
    Ok(records)
}

/// The record `id`, deleted or not.
pub(super) fn find<R: UserRecord>(
    connection: &Connection,
    id: &str,
) -> Result<Option<R>, DataError> {
    Ok(select(connection, "WHERE t.id=?1", [id])?.pop())
}

/// A table generated from the document, for what walks over all of them.
pub(super) struct UserTable {
    pub name: &'static str,
    #[cfg(test)]
    pub columns: fn() -> Vec<super::record::Column>,
    /// Its records field by field, for the restore preview, which compares two
    /// states of any of them.
    pub rows: fn(&Connection) -> Result<Vec<Value>, DataError>,
    /// Whether this version can read a record of the document.
    pub reads: fn(&Value) -> bool,
    /// Generates the whole table.
    pub generate: fn(&Transaction<'_>, &mut AutoCommit) -> Result<(), DataError>,
    /// Generates the row of one record, or the table where that is not enough.
    pub generate_record: fn(&Transaction<'_>, &mut AutoCommit, &str) -> Result<(), DataError>,
}

const fn user_table<R: UserRecord>() -> UserTable {
    UserTable {
        name: R::TABLE,
        #[cfg(test)]
        columns: super::record::columns::<R>,
        rows: |connection| {
            let records = all::<R>(connection)?;
            records.iter().map(to_row::<R, false>).collect()
        },
        reads: |row| from_row::<R>(row).is_ok_and(|record| record.is_usable()),
        generate: user_document::generate_table::<R>,
        generate_record: user_document::generate_record::<R>,
    }
}

/// The tables the document generates, courses first: other records' course
/// references are read by them.
pub(super) const USER_TABLES: &[UserTable] = &[
    user_table::<Course>(),
    user_table::<Membership>(),
    user_table::<CourseOverride>(),
    user_table::<PlanItem>(),
    user_table::<PersonalEvent>(),
    user_table::<CalendarException>(),
    user_table::<AssignmentMark>(),
    user_table::<IntensiveSchedule>(),
    user_table::<ScheduleOverride>(),
    user_table::<Subscription>(),
    user_table::<SessionRecord>(),
];

#[cfg(test)]
#[path = "../tests/data__user_tables.rs"]
mod tests;
