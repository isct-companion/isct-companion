//! The read side of the school records: what the official academic identity
//! fills into a fresh profile, and what the workspace's courses show of the
//! catalog. Courses themselves are merged when their sources are written
//! (`course_merge`).
use super::*;
use app_rules::schedule::school_reads::CatalogEntry;
use app_rules::workspace::academic_profile::apply_school_identity;
use app_rules::workspace::records::{array, text_or_empty as text};
use std::collections::BTreeMap;

/// Fills the department and a fresh study profile from the 教務 academic
/// identity; choices the person made win.
pub(super) fn apply_academic_identity(
    connection: &Connection,
    workspace: &mut Value,
) -> Result<(), DataError> {
    if let Some(identity) = read_setting(connection, "kyomuAcademicIdentity")? {
        apply_school_identity(workspace, &identity);
    }
    Ok(())
}

/// What the workspace's courses show of the catalog offerings they name,
/// which the workspace does not carry.
pub(super) fn catalog_entries(
    connection: &Connection,
    workspace: &Value,
) -> Result<BTreeMap<String, CatalogEntry>, DataError> {
    let catalog = super::course_merge::offerings_by_id(
        connection,
        array(workspace, "courses")
            .iter()
            .map(|course| text(course, "offeringId"))
            .filter(|id| !id.is_empty()),
    )?;
    let mut named = BTreeMap::new();
    for course in array(workspace, "courses") {
        let id = text(course, "offeringId");
        if let Some(offering) = catalog.get(id).filter(|_| !named.contains_key(id)) {
            named.insert(
                id.to_owned(),
                CatalogEntry {
                    code: text(offering, "code").to_owned(),
                    format: serde_json::from_value(offering["format"].clone())?,
                    untimed_rooms: app_rules::schedule::course_rooms::untimed_rooms(offering),
                },
            );
        }
    }
    Ok(named)
}
