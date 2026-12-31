//! The person's tables, whose columns are their struct's fields: those generated
//! from the document, and `scheduled_tasks`, which no document holds.
use super::record::record;
use super::tables::{table, Table};
use app_rules::workspace::contracts::{
    AssignmentMark, CalendarException, Course, CourseOverride, IntensiveSchedule, Membership,
    PersonalEvent, PlanItem, ScheduleChange, ScheduleOverride, ScheduledTask, SessionChange,
    SessionRecord, Subscription, SyncMeta,
};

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

/// What only this device has, so nothing can give a row of it again.
pub(super) const DEVICE_TABLES: &[Table] = &[table::<ScheduledTask, false>()];

/// The tables the document generates.
pub(super) const USER_TABLES: &[Table] = &[
    table::<Course, false>(),
    table::<Membership, false>(),
    table::<PlanItem, false>(),
    table::<PersonalEvent, false>(),
    table::<CalendarException, false>(),
    table::<AssignmentMark, false>(),
    table::<IntensiveSchedule, false>(),
    table::<Subscription, false>(),
    table::<ScheduleOverride, false>(),
    table::<SessionRecord, false>(),
    table::<CourseOverride, false>(),
];

#[cfg(test)]
#[path = "../tests/data__user_tables.rs"]
mod tests;
