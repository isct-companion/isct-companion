//! Personal catalog plans and their offline descriptions. The descriptions
//! are input to draft projection only, even when a school course shares
//! their offering key.

use super::*;
use app_rules::workspace::contracts::{Course, PlanItem};

/// The device's course for a plan. The row's own ID is independent of this
/// mapping and remains the sync and undo identity.
pub(super) fn course_of_plan(
    connection: &Connection,
    plan: &PlanItem,
) -> Result<Option<String>, DataError> {
    let id = course_named(connection, plan.offering_key())?;
    Ok(id.or_else(|| plan.course_id.clone()))
}

/// The device's course for a saved description.
pub(super) fn course_described(
    connection: &Connection,
    description: &Course,
) -> Result<Option<String>, DataError> {
    course_named(connection, description.offering_key())
}

fn course_named(
    connection: &Connection,
    offering: Option<String>,
) -> Result<Option<String>, DataError> {
    offering.map_or(Ok(None), |key| course_keys::lookup(connection, &key))
}

pub(super) fn project_plan_courses(
    connection: &Connection,
    plans: &mut [PlanItem],
) -> Result<(), DataError> {
    for plan in plans {
        plan.course_id = course_of_plan(connection, plan)?;
    }
    Ok(())
}
