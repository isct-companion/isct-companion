use super::*;
use app_rules::merge::drafts::offering_key as offering_key_of;
use app_rules::workspace::contracts::Course;
use app_rules::workspace::course_ids::{is_formal, lms_key, manual_key, offering_key};
use app_rules::workspace::records::string_field;

/// A personal record may refer to a saved catalog description by its own
/// record ID. Its offering still identifies the course after a device change.
fn described_offering(connection: &Connection, id: &str) -> Result<Option<String>, DataError> {
    let course: Option<Course> = user_tables::find(connection, id)?;
    let described = course.filter(Course::is_description);
    Ok(described.and_then(|course| course.offering_key()))
}

fn offering_of_description(course: &Value) -> Option<String> {
    let described = course["source"]["provider"] == "kyomu";
    described.then(|| offering_key_of(course)).flatten()
}

/// The reference a synced copy names `course_id` by: a formal id as it is,
/// else its most authoritative external key, or the id itself when it has
/// none (a course made on a device is known by its own id).
fn external_of(
    connection: &Connection,
    course_id: &str,
    described: impl Fn(&str) -> Result<Option<String>, DataError>,
) -> Result<String, DataError> {
    // A formal id is the same on every device (`synced-records-use-course-keys` v2).
    if is_formal(course_id) {
        return Ok(course_id.to_owned());
    }
    let key = keys_of(connection, course_id)?
        .into_iter()
        .find(|key| !key.starts_with("internal:"));
    if key.as_deref().is_none_or(|key| key.starts_with("manual:")) {
        if let Some(offering) = described(course_id)? {
            return Ok(offering);
        }
    }
    Ok(key.unwrap_or_else(|| course_id.to_owned()))
}

/// The internal id a synced reference names on this device. A key not seen
/// yet gets a course of its own that school data joins once it names the same
/// key; an id from before course keys reads as the key it was made from
/// (`2026-202602431` the offering, `2026-lms-42` the LMS course); anything
/// else names a course made on a device by its own id.
fn internal_of(transaction: &Transaction<'_>, reference: &str) -> Result<String, DataError> {
    // Formal ids are the same here; the offering key finds it again.
    if is_formal(reference) {
        if let Some(key) = offering_key(reference[9..13].parse().unwrap_or(0), &reference[14..]) {
            match lookup(transaction, &key)? {
                None => insert(transaction, &key, reference)?,
                Some(temporary)
                    if !is_formal(&temporary) && !is_manual_course(transaction, &temporary)? =>
                {
                    // A formal cloud reference proves the exact offering even
                    // before the receiving device downloads the registry.
                    absorb(transaction, &temporary, reference)?;
                }
                Some(_) => {}
            }
        }
        return Ok(reference.to_owned());
    }
    let (kind, rest) = reference.split_once(':').unwrap_or_default();
    if matches!(kind, "offering" | "lms" | "kyomu" | "catalog") && !rest.is_empty() {
        return resolve(transaction, &[reference.to_owned()]);
    }
    let record_id = reference.strip_prefix("manual:").unwrap_or(reference);
    if let Some(offering) = described_offering(transaction, record_id)? {
        return resolve(transaction, &[offering]);
    }
    if matches!(kind, "manual" | "internal") && !rest.is_empty() {
        return resolve_or(transaction, &[reference.to_owned()], Some(rest));
    }
    if let Some((year, tail)) = reference.split_once('-') {
        if let Ok(year) = year.parse::<i32>() {
            if let Some(key) = offering_key(year, tail) {
                return resolve(transaction, &[key]);
            }
            if let Some(lms_id) = tail
                .strip_prefix("lms-")
                .filter(|id| id.parse::<u64>().is_ok())
            {
                return resolve(transaction, &[lms_key(lms_id)]);
            }
        }
    }
    resolve_or(transaction, &[manual_key(reference)], Some(reference))
}

/// `row` as a synced copy carries it: course references by external key
/// (`approach/course-internal-id`).
pub(crate) fn to_synced(
    connection: &Connection,
    table: &str,
    row: &mut Value,
) -> Result<(), DataError> {
    references::map_synced(table, row, |id| {
        external_of(connection, id, |id| described_offering(connection, id))
    })
}

/// [`to_synced`] for a row of an older store, whose `courses` are not in a
/// table this version reads.
pub(crate) fn to_synced_among(
    connection: &Connection,
    courses: &[Value],
    table: &str,
    row: &mut Value,
) -> Result<(), DataError> {
    let described = |id: &str| {
        let course = courses.iter().find(|course| course["id"] == id);
        Ok(course.and_then(offering_of_description))
    };
    references::map_synced(table, row, |id| external_of(connection, id, described))
}

/// A synced copy of `row` as this device stores it: course references by
/// internal id.
pub(crate) fn from_synced(
    transaction: &Transaction<'_>,
    table: &str,
    row: &mut Value,
) -> Result<(), DataError> {
    if table == "manual_courses" {
        if app_rules::merge::drafts::is_description(row) {
            if let Some(key) = app_rules::merge::drafts::offering_key(row) {
                resolve(transaction, &[key])?;
            }
        } else {
            let id = string_field(row, "id")?;
            // An edited school course names its offering, which finds the
            // course it is a copy of.
            let offering = row
                .get("termId")
                .and_then(Value::as_str)
                .and_then(|term| term.get(..4)?.parse::<i32>().ok())
                .zip(row.get("offeringId").and_then(Value::as_str))
                .and_then(|(year, offering)| offering_key(year, offering));
            let keys: Vec<String> = offering.into_iter().chain([manual_key(id)]).collect();
            resolve_or(transaction, &keys, Some(id))?;
        }
    }
    references::map_synced(table, row, |reference| internal_of(transaction, reference))
}
