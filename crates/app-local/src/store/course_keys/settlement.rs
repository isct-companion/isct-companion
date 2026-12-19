use super::*;
use app_rules::workspace::course_ids::{is_formal, manual_key, offering_key};

/// Gives every temporary course its formal id where the registry now names
/// its subject (`approach/course-internal-id`), keeping the old id as an
/// alias; a course the person made keeps its own. Runs when the store opens,
/// when Isct-Data's registry or catalog changes and with a school write's
/// keys; running it again changes nothing. Returns the courses that moved.
pub(crate) fn settle(transaction: &Transaction<'_>) -> Result<usize, DataError> {
    let ids: Vec<String> = {
        let mut statement = transaction.prepare("SELECT DISTINCT course_id FROM course_keys")?;
        let ids = statement
            .query_map([], |row| row.get(0))?
            .collect::<Result<Vec<_>, _>>()?;
        ids
    };
    // A saved catalog description keeps its own record id; its offering is
    // what names the course, so that key resolves (`catalog_drafts`).
    let described: Vec<String> = {
        let mut statement = transaction.prepare(
            "SELECT value FROM manual_courses
             WHERE deleted_at IS NULL AND json_extract(value,'$.source.provider')='kyomu'",
        )?;
        let rows = statement
            .query_map([], |row| row.get(0))?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };
    for raw in described {
        let row: Value = serde_json::from_str(&raw)?;
        if let Some(key) = app_rules::merge::drafts::offering_key(&row) {
            resolve(transaction, &[key])?;
        }
    }
    // An edited school course whose id no key names (or no offering key
    // does) still names its offering in its own row.
    let edited: Vec<(String, Option<String>)> = {
        let mut statement = transaction.prepare(
            "SELECT id, json_extract(value,'$.termId') || ':' || json_extract(value,'$.offeringId')
             FROM manual_courses
             WHERE deleted_at IS NULL AND COALESCE(json_extract(value,'$.offeringId'),'')<>''
               AND COALESCE(json_extract(value,'$.source.provider'),'')<>'kyomu'",
        )?;
        let rows = statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };
    let own_offering = |id: &str| {
        edited
            .iter()
            .find(|(edited, _)| edited == id)
            .and_then(|(_, offering)| offering.as_deref())
            .and_then(|offering| offering.split_once(':'))
            .and_then(|(term, offering)| offering_key(term.get(..4)?.parse().ok()?, offering))
    };
    let mut ids = ids;
    for (id, _) in &edited {
        if !ids.contains(id) {
            ids.push(id.clone());
        }
    }
    let mut moved = 0;
    for id in ids {
        if is_formal(&id) || is_manual_course(transaction, &id)? {
            continue;
        }
        let mut keys = keys_of(transaction, &id)?;
        let own =
            own_offering(&id).filter(|_| !keys.iter().any(|key| key.starts_with("offering:")));
        keys.extend(own.clone());
        if let Some(formal) = formal_of_keys(transaction, &keys, None)? {
            absorb(transaction, &id, &formal)?;
            if let Some(key) = own {
                transaction.execute(
                    "INSERT OR IGNORE INTO course_keys(key, course_id, updated_at) VALUES (?1, ?2, ?3)",
                    params![key, formal, now()],
                )?;
            }
            moved += 1;
        }
    }
    // A copy of an edited course a sync brought under an id its course has
    // since left (another device's, or this device's before it settled)
    // joins the course.
    let edited: Vec<String> = {
        let mut statement = transaction.prepare(
            "SELECT id FROM manual_courses
             WHERE deleted_at IS NULL AND COALESCE(json_extract(value,'$.offeringId'),'')<>''
               AND COALESCE(json_extract(value,'$.source.provider'),'')<>'kyomu'",
        )?;
        let ids = statement
            .query_map([], |row| row.get(0))?
            .collect::<Result<Vec<_>, _>>()?;
        ids
    };
    for id in edited {
        if let Some(course) = lookup(transaction, &manual_key(&id))?
            .filter(|course| *course != id && is_formal(course))
        {
            move_edited_course(transaction, &id, &course)?;
            moved += 1;
        }
    }
    Ok(moved)
}

/// The person's copy of a school course they edited is kept under the
/// course's id, so it moves with the course: the copy goes to `into` with its
/// revision and content (another device that settles writes the same), and
/// the copy under `from` becomes a tombstone, so cloud copies drop it too.
pub(super) fn move_edited_course(
    transaction: &Transaction<'_>,
    from: &str,
    into: &str,
) -> Result<(), DataError> {
    let stored: Option<String> = transaction
        .query_row(
            "SELECT value FROM manual_courses WHERE id=?1 AND deleted_at IS NULL
             AND COALESCE(json_extract(value,'$.offeringId'),'')<>''
             AND COALESCE(json_extract(value,'$.source.provider'),'')<>'kyomu'",
            [from],
            |row| row.get(0),
        )
        .optional()?;
    let Some(stored) = stored else {
        return Ok(());
    };
    let mut value: Value = serde_json::from_str(&stored)
        .map_err(|_| DataError::storage("manual_courses contains invalid JSON"))?;
    let held: Option<String> = transaction
        .query_row(
            "SELECT value FROM manual_courses WHERE id=?1",
            [into],
            |row| row.get(0),
        )
        .optional()?;
    let held = held
        .as_deref()
        .map(serde_json::from_str::<Value>)
        .transpose()?;
    let previous = value.clone();
    let mut moved = value.clone();
    moved["id"] = into.into();
    if let Some(held) = &held {
        moved = app_rules::merge::edit_history::merge("manual_courses", held, &moved);
    }
    if held.as_ref() != Some(&moved) {
        upsert_row(transaction, "manual_courses", &moved, true)?;
    }
    transaction.execute(
        "INSERT OR IGNORE INTO course_keys(key, course_id, updated_at) VALUES (?1, ?2, ?3)",
        params![manual_key(into), into, now()],
    )?;
    let device = read_setting(transaction, "deviceId")?
        .and_then(|id| id.as_str().map(str::to_owned))
        .unwrap_or_else(|| "core".into());
    let timestamp = now();
    let revision = value["rev"]
        .as_u64()
        .and_then(|revision| revision.checked_add(1))
        .ok_or_else(|| DataError::storage("course revision cannot advance"))?;
    value["rev"] = revision.into();
    value["updatedAt"] = timestamp.clone().into();
    value["updatedBy"] = device.into();
    value["deletedAt"] = timestamp.into();
    app_rules::merge::edit_history::record("manual_courses", Some(&previous), &mut value);
    upsert_row(transaction, "manual_courses", &value, true)?;
    Ok(())
}
