//! Whether a published file is in the store: the live rows `apply` wrote for
//! it.
#[cfg(feature = "campus-map")]
use crate::store::campus_map_units;
use crate::store::{room_table_rooms, DataError};
use app_rules::freshness::reference::{FileScope, COURSES_KIND};
use rusqlite::Connection;

/// Whether any live row one reference file published is stored.
pub fn has_stored_rows(
    connection: &Connection,
    kind: &str,
    scope: FileScope,
) -> Result<bool, DataError> {
    let year = match scope {
        FileScope::AcademicYear(year) | FileScope::AdmissionYear(year) => year,
        #[cfg(feature = "campus-map")]
        FileScope::Campus => return Ok(campus_map_units(connection)? > 0),
        FileScope::Rooms => return Ok(room_table_rooms(connection)? > 0),
        FileScope::Subjects => return exists(connection, "SELECT 1 FROM subjects", []),
    };
    if kind == COURSES_KIND {
        return exists(
            connection,
            "SELECT 1 FROM offerings
             WHERE year=?1 AND missing_since IS NULL AND deleted_at IS NULL",
            [year],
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
    for (table, prefix) in sources {
        let rows = format!(
            "SELECT 1 FROM {table}
             WHERE id LIKE ?1 AND missing_since IS NULL AND deleted_at IS NULL"
        );
        if exists(connection, &rows, [format!("{prefix}:{year}:%")])? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn exists(
    connection: &Connection,
    rows: &str,
    params: impl rusqlite::Params,
) -> Result<bool, DataError> {
    connection
        .query_row(&format!("SELECT EXISTS({rows} LIMIT 1)"), params, |row| {
            row.get(0)
        })
        .map_err(DataError::from)
}
