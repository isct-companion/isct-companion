//! Personal catalog plans and their offline descriptions. The descriptions
//! are input to draft projection only, even when a school course shares
//! their offering key.

use super::*;
use app_rules::merge::drafts::offering_key;

/// The device's course for a plan or a saved description. The row's own ID
/// is independent of this mapping and remains the sync and undo identity.
pub(super) fn course_id(connection: &Connection, row: &Value) -> Result<Option<String>, DataError> {
    let id = match offering_key(row) {
        Some(key) => course_keys::lookup(connection, &key)?,
        None => None,
    };
    Ok(id.or_else(|| row["courseId"].as_str().map(str::to_owned)))
}

pub(super) fn project_plan_courses(
    connection: &Connection,
    plans: &mut [Value],
) -> Result<(), DataError> {
    for plan in plans {
        if let Some(id) = course_id(connection, plan)? {
            plan["courseId"] = id.into();
        }
    }
    Ok(())
}
