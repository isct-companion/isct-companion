//! How much of a published file is in the store: the live rows `apply` wrote
//! for it.
#[cfg(feature = "campus-map")]
use crate::store::campus_map_units;
use crate::store::{room_table_rooms, DataError};
use app_rules::freshness::reference::{FileScope, COURSES_KIND};
use rusqlite::Connection;

/// Live rows one reference file published; the campus map counts its units.
pub fn stored_rows(
    connection: &Connection,
    kind: &str,
    scope: FileScope,
) -> Result<usize, DataError> {
    let count = |sql: &str, year: Option<i32>| -> Result<usize, DataError> {
        let count: i64 = connection
            .query_row(sql, rusqlite::params_from_iter(year), |row| row.get(0))
            .map_err(DataError::from)?;
        Ok(usize::try_from(count).unwrap_or(0))
    };
    let year = match scope {
        FileScope::AcademicYear(year) | FileScope::AdmissionYear(year) => year,
        #[cfg(feature = "campus-map")]
        FileScope::Campus => return campus_map_units(connection),
        FileScope::Rooms => return room_table_rooms(connection),
        FileScope::Subjects => return count("SELECT COUNT(*) FROM subjects", None),
    };
    if kind == COURSES_KIND {
        return count(
            "SELECT COUNT(*) FROM offerings
             WHERE year=?1 AND missing_since IS NULL AND deleted_at IS NULL",
            Some(year),
        );
    }
    let sources: &[(&str, &str)] = match kind {
        "calendar" => &[("academic_calendar", "calendar")],
        "departments" => &[("departments", "cohort"), ("recommended_courses", "cohort")],
        "important-dates" => &[("important_dates", "important-date")],
        "exams" => &[("exams", "exam"), ("exams", "exam-week-class")],
        "class-schedules" => &[("class_schedules", "class-schedule")],
        _ => {
            return Err(DataError::InvalidInput(
                "unsupported subscription type".into(),
            ))
        }
    };
    let mut rows = 0;
    for (table, prefix) in sources {
        let count: i64 = connection
            .query_row(
                &format!(
                    "SELECT COUNT(*) FROM {table}
                     WHERE id LIKE ?1 AND missing_since IS NULL AND deleted_at IS NULL"
                ),
                [format!("{prefix}:{year}:%")],
                |row| row.get(0),
            )
            .map_err(DataError::from)?;
        rows += usize::try_from(count).unwrap_or(0);
    }
    Ok(rows)
}
