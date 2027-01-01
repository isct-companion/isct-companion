//! The records of the workspace: what every one has, and which of them show.
use crate::error::RuleError;
use crate::workspace::contracts::{
    AcademicCalendarDay, Assignment, AssignmentMark, CalendarException, ClassSchedule, Course,
    CourseOverride, Department, Exam, GpaSummary, ImportantDate, IntensiveSchedule, Material,
    Membership, Offering, PersonalEvent, PlanItem, RecommendedCourse, ScheduleOverride,
    ScheduledTask, SessionRecord, Subscription, SyncMeta,
};
use crate::workspace::records::normalize_optional_nulls;
use crate::workspace::school_records::{
    GpaByTerm, Grade, LmsCourseRecord, Registration, RegistrationState, RequirementProgress,
};
use crate::workspace::versions::canonical_numbers;
use serde::ser::Error as _;
use serde::{Serialize, Serializer};
use serde_json::Value;

/// A record as every table keeps it: under an id, with a revision and who wrote
/// it when, and deleted rather than gone.
pub trait Stored {
    fn meta(&self) -> &SyncMeta;
    fn meta_mut(&mut self) -> &mut SyncMeta;
    /// Since when the school no longer lists it.
    fn missing_since(&self) -> Option<&str>;

    fn is_deleted(&self) -> bool {
        self.meta().deleted_at.is_some()
    }

    /// Neither deleted nor missing. Course details keep what the school no
    /// longer lists until it is deleted.
    fn is_visible(&self) -> bool {
        !self.is_deleted() && self.missing_since().is_none()
    }
}

/// Lists the records whose table says in the same place that the school no longer
/// lists one.
macro_rules! stored {
    (|$record:ident| $missing_since:expr; $($name:ident),+ $(,)?) => {
        $(impl Stored for $name {
            fn meta(&self) -> &SyncMeta {
                &self.meta
            }
            fn meta_mut(&mut self) -> &mut SyncMeta {
                &mut self.meta
            }
            fn missing_since(&self) -> Option<&str> {
                let $record = self;
                $missing_since
            }
        })+
    };
}
stored!(|record| record.missing_since.as_deref();
    Course, Membership, Assignment, Material, AcademicCalendarDay, GpaSummary, Department,
    RecommendedCourse, ImportantDate, ClassSchedule, Exam, Offering);
stored!(|record| record.origin.missing_since.as_deref();
    RegistrationState, Grade, RequirementProgress, GpaByTerm, Registration, LmsCourseRecord);
// The person's own, which no school lists.
stored!(|_record| None;
    PlanItem, PersonalEvent, CalendarException, IntensiveSchedule, ScheduleOverride, SessionRecord,
    Subscription, ScheduledTask, AssignmentMark, CourseOverride);

/// The rows a screen shows, in their order.
pub fn visible<T: Stored>(rows: &[T]) -> impl Iterator<Item = &T> {
    rows.iter().filter(|row| row.is_visible())
}

/// The row `id` of [`visible`].
pub fn by_id<'a, T: Stored>(rows: &'a [T], id: &str) -> Option<&'a T> {
    visible(rows).find(|row| row.meta().id == id)
}

/// A row whose label is shown in the content language, whatever languages it has.
#[derive(Clone, Debug)]
pub struct Shown<T> {
    pub row: T,
    pub label: String,
}

impl<T: Serialize> Serialize for Shown<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut row = shell_json(&self.row).map_err(S::Error::custom)?;
        row["label"] = self.label.as_str().into();
        row.serialize(serializer)
    }
}

/// A row as the shells receive it: a field without a value is left out, or kept
/// as `null` where its absence has meaning, and a whole number has no fraction.
pub fn shell_json<T: Serialize>(row: &T) -> Result<Value, RuleError> {
    let mut row = serde_json::to_value(row)?;
    normalize_optional_nulls(&mut row);
    canonical_numbers(&mut row);
    Ok(row)
}
