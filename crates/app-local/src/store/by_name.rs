//! Records by the name of their table and as JSON, for tests that seed and read
//! back any of them.
use super::record::{select, upsert, Record};
use super::record_json::{from_row, to_row};
use super::school_tables::ReadRow;
use super::*;
use app_rules::workspace::checks::read_draft;
use app_rules::workspace::contracts::{
    AcademicCalendarDay, Assignment, AssignmentMark, CalendarException, ClassSchedule, Course,
    CourseOverride, Department, Exam, GpaSummary, ImportantDate, IntensiveSchedule, Material,
    Membership, Offering, PersonalEvent, PlanItem, RecommendedCourse, ScheduleOverride,
    ScheduledTask, SessionRecord, Subscription,
};
use app_rules::workspace::school_records::{
    GpaByTerm, Grade, LmsCourseRecord, Registration, RegistrationState, RequirementProgress,
};

macro_rules! of_table {
    ($table:expr, $record:ident => $body:expr, $other:expr, $($name:literal: $type:ty),+ $(,)?) => {
        match $table {
            $($name => { type $record = $type; $body })+
            _ => $other,
        }
    };
}

macro_rules! of_user_table {
    ($table:expr, $record:ident => $body:expr, $other:expr) => {
        of_table!($table, $record => $body, $other,
            "manual_courses": Course, "manual_memberships": Membership, "plan_items": PlanItem,
            "personal_events": PersonalEvent, "calendar_exceptions": CalendarException,
            "assignment_marks": AssignmentMark, "course_overrides": CourseOverride,
            "intensive_schedules": IntensiveSchedule, "schedule_overrides": ScheduleOverride,
            "session_records": SessionRecord, "subscriptions": Subscription,
            "scheduled_tasks": ScheduledTask)
    };
}

macro_rules! of_school_table {
    ($table:expr, $record:ident => $body:expr) => {
        of_table!($table, $record => $body, Err("there is no such table of records".into()),
            "lms_courses": ReadRow<LmsCourseRecord>, "lms_items": ReadRow<Material>,
            "assignments": ReadRow<Assignment>, "registrations": ReadRow<Registration>,
            "registration_states": ReadRow<RegistrationState>, "grades": ReadRow<Grade>,
            "requirement_progress": ReadRow<RequirementProgress>,
            "gpa_summary": ReadRow<GpaSummary>, "gpa_by_term": ReadRow<GpaByTerm>,
            "academic_calendar": ReadRow<AcademicCalendarDay>,
            "departments": ReadRow<Department>,
            "recommended_courses": ReadRow<RecommendedCourse>,
            "important_dates": ReadRow<ImportantDate>, "class_schedules": ReadRow<ClassSchedule>,
            "exams": ReadRow<Exam>, "offerings": Offering)
    };
}

fn rows<R, const NULLS: bool>(connection: &Connection, rest: &str) -> Result<Vec<Value>, DataError>
where
    R: Record + serde::Serialize,
{
    let found = select::<R>(connection, rest, [])?;
    found.iter().map(to_row::<R, NULLS>).collect()
}

/// Every row of a table.
pub(crate) fn read_rows(connection: &Connection, table: &str) -> Result<Vec<Value>, DataError> {
    let all = "ORDER BY t.id";
    of_user_table!(table, R => rows::<R, false>(connection, all),
        of_school_table!(table, R => rows::<R, true>(connection, all)))
}

/// The rows of a school table the school still lists.
pub(crate) fn read_visible_rows(
    connection: &Connection,
    table: &str,
) -> Result<Vec<Value>, DataError> {
    let listed = "WHERE t.missing_since IS NULL ORDER BY t.id";
    of_school_table!(table, R => rows::<R, true>(connection, listed))
}

pub(crate) fn upsert_row(
    transaction: &Transaction<'_>,
    table: &str,
    row: &Value,
) -> Result<(), DataError> {
    of_user_table!(table, R => Ok(upsert(transaction, &from_row::<R>(row)?)?),
        of_school_table!(table, R => Ok(upsert(transaction, &from_row::<R>(row)?)?)))
}

impl DataStore {
    /// An unchecked user write; production writers save the record they read
    /// (`WorkspaceWrite::save_read`).
    pub fn put_user_record(&self, table: &str, value: Value) -> Result<Value, DataError> {
        self.put_user_record_checked(table, value, WorkspaceChangeSource::UserIntent, None)
    }

    pub fn put_user_record_checked(
        &self,
        table: &str,
        value: Value,
        source: WorkspaceChangeSource,
        expected_rev: Option<u64>,
    ) -> Result<Value, DataError> {
        of_user_table!(table, R => {
            let record: R = read_draft(table, value)?;
            let saved = self.user_write(source, |write| write.save_read(&record, expected_rev))?;
            to_row::<R, false>(&saved)
        }, Err("table is not user-owned".into()))
    }

    pub fn delete_user_record(&self, table: &str, id: &str) -> Result<bool, DataError> {
        self.delete_user_record_checked(table, id, None)
    }

    /// A user delete, as a test stands in for one racing background work.
    pub fn delete_user_record_checked(
        &self,
        table: &str,
        id: &str,
        expected_rev: Option<u64>,
    ) -> Result<bool, DataError> {
        of_user_table!(table, R => {
            let source = WorkspaceChangeSource::UserIntent;
            let deleted = self.user_write(source, |write| write.delete::<R>(id, expected_rev))?;
            Ok(deleted.is_some())
        }, Err("table is not user-owned".into()))
    }

    /// Every row of a user table, deleted ones included.
    pub fn user_rows(&self, table: &str) -> Result<Vec<Value>, DataError> {
        read_rows(&*self.open()?, table)
    }

    /// The rows of a school table the school still lists.
    pub fn table_rows(&self, table: &str) -> Result<Vec<Value>, DataError> {
        read_visible_rows(&*self.open()?, table)
    }
}
