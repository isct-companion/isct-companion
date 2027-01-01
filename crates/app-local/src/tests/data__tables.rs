use super::*;
use crate::store::course_merge::{MergedCourse, MergedMembership, MergedTerm};
use crate::store::record::columns;
use crate::store::{migrations, school_tables, user_tables};
use app_rules::schedule::course_rooms::RoomChange;
use app_rules::workspace::backup::USER_BACKUP_TABLES;
use app_rules::workspace::contracts::ScheduledTask;

/// A field of a struct without its column, or of another type, would only
/// show once such a row is read or written.
#[test]
fn a_table_declares_exactly_its_structs_fields() {
    let mut names: Vec<_> = user_tables::USER_TABLES.iter().map(|t| t.name).collect();
    let mut generated = USER_BACKUP_TABLES.to_vec();
    names.sort_unstable();
    generated.sort_unstable();
    assert_eq!(names, generated);
    let connection = migrations::open_in_memory().unwrap();
    let school = school_tables::SCHOOL_TABLES
        .iter()
        .map(|t| (t.name, t.columns));
    let user = user_tables::USER_TABLES.iter().map(|t| (t.name, t.columns));
    let listed = user.chain(school);
    let mut tables: Vec<_> = listed.map(|(name, columns)| (name, columns())).collect();
    tables.extend([
        (ScheduledTask::TABLE, columns::<ScheduledTask>()),
        (RoomChange::TABLE, columns::<RoomChange>()),
        (MergedCourse::TABLE, columns::<MergedCourse>()),
        (MergedMembership::TABLE, columns::<MergedMembership>()),
        (MergedTerm::TABLE, columns::<MergedTerm>()),
    ]);
    for (table, columns) in tables {
        let strict: bool = connection
            .query_row("SELECT strict FROM pragma_table_list(?1)", [table], |row| row.get(0))
            .unwrap();
        assert!(strict, "{table}");
        let mut declared: Vec<(String, String, bool)> = connection
            .prepare("SELECT name, type, NOT \"notnull\" FROM pragma_table_info(?1)")
            .unwrap()
            .query_map([table], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let mut fields: Vec<_> = columns
            .iter()
            .map(|column| (column.name.to_owned(), column.sql_type.to_owned(), column.nullable))
            .collect();
        if table == "offerings" {
            // Stable local key for the FTS index, never a catalog field.
            declared.retain(|(name, _, _)| name != "row_id");
        }
        declared.sort();
        fields.sort();
        assert_eq!(declared, fields, "{table}");
    }
}
