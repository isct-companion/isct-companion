//! What the workspace's courses show of the catalog. Courses themselves are
//! merged when their sources are written (`course_merge`).
use super::*;
use app_rules::schedule::school_reads::CatalogEntry;
use app_rules::workspace::contracts::Course;
use std::collections::BTreeMap;

/// What the workspace's courses show of the catalog offerings they name,
/// which the workspace does not carry.
pub(super) fn catalog_entries(
    connection: &Connection,
    courses: &[Course],
) -> Result<BTreeMap<String, CatalogEntry>, DataError> {
    let named = courses
        .iter()
        .filter_map(|course| course.offering_id.as_deref());
    let named: BTreeSet<_> = named.filter(|id| !id.is_empty()).collect();
    let offerings = course_merge::offerings_by_id(connection, named)?.into_iter();
    Ok(offerings
        .map(|(id, offering)| (id, offering.into()))
        .collect())
}
