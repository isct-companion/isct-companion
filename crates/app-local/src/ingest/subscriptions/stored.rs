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
    let sources: &[&str] = match kind {
        "calendar" => &["academic_calendar"],
        "departments" => &["departments", "recommended_courses"],
        "important-dates" => &["important_dates"],
        "exams" => &["exams"],
        "class-schedules" => &["class_schedules"],
        _ => return Err(DataError::InvalidInput("unsupported subscription type".into())),
    };
    for table in sources {
        let field = year_column(table);
        let sql = format!("SELECT 1 FROM {table} WHERE {field}=?1 AND missing_since IS NULL AND deleted_at IS NULL");
        if exists(connection, &sql, [year])? {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) fn year_column(table: &str) -> &'static str {
    match table {
        "departments" | "recommended_courses" => "admission_year",
        _ => "academic_year",
    }
}

fn exists(
    connection: &Connection,
    rows: &str,
    params: impl rusqlite::Params,
) -> Result<bool, DataError> {
    connection
        .query_row(&format!("SELECT EXISTS({rows} LIMIT 1)"), params, |row| row.get(0))
        .map_err(DataError::from)
}
