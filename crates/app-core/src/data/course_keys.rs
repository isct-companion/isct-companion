//! Course identity (`approach/course-internal-id` v2, `approach/course-id-merge`
//! v2).
//!
//! A course on the timetable is one offering of a subject. Its id is formal
//! when Isct-Data's subject registry names its subject: `{subject}.{year}.
//! {offering}` ([`formal_id`]), the same on every device, so subject-level
//! data (colours) finds the subject in it and offering-level data stays with
//! that year's class (`d/3b715b`). Otherwise the course gets a temporary id,
//! `u` and hex ([`temporary_id`]), which no formal id can be; ids minted
//! before (UUIDv7, `2026-202602431`, `2026-lms-42`) are temporary alike.
//!
//! Adapters know a course only by external keys: the 9-digit offering id (the
//! same number LMS keeps as `idnumber`, 教務 as jwc and the syllabus as its
//! course id), the LMS course id, a 教務 key. `course_keys` maps each key to
//! the internal id. A write resolves the keys of the record it stores by exact
//! match only: an offering's subject comes from its code (the catalog's, or
//! the one the source prints), and a code never names more than a subject.
//! When a record links keys that so far named two internal ids, or a
//! temporary course turns out to have a formal id ([`settle`]), the formal (or
//! offering) course absorbs the other in the same transaction: every key and
//! every local record that named the other id moves to it, and the other id
//! stays reachable as the key `internal:<id>`. Two formal courses never merge,
//! and a course the person made keeps its own id.
use super::*;
use std::collections::HashMap;

/// The key of a catalog offering, when `offering` is a 9-digit offering id.
pub(crate) fn offering_key(year: i32, offering: &str) -> Option<String> {
    ((1000..=9999).contains(&year)
        && offering.len() == 9
        && offering.bytes().all(|byte| byte.is_ascii_digit()))
    .then(|| format!("offering:{year}:{offering}"))
}

pub(crate) fn lms_key(lms_id: impl std::fmt::Display) -> String {
    format!("lms:{lms_id}")
}

pub(crate) fn kyomu_key(year: i32, external: &str) -> String {
    format!("kyomu:{year}:{external}")
}

/// The id of an offering whose subject the registry names.
pub(crate) fn formal_id(subject: &str, year: i32, offering: &str) -> String {
    format!("{subject}.{year}.{offering}")
}

/// Whether `id` is a formal course id: an 8-hex subject, a year and a
/// 9-digit offering.
pub(crate) fn is_formal(id: &str) -> bool {
    let mut parts = id.split('.');
    let (Some(subject), Some(year), Some(offering), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    subject.len() == 8
        && subject
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        && year.len() == 4
        && year.bytes().all(|byte| byte.is_ascii_digit())
        && crate::catalog::valid_offering(offering)
}

/// The subject a formal course id names; `None` for any other id.
pub(crate) fn subject_of(id: &str) -> Option<&str> {
    is_formal(id).then(|| &id[..8])
}

/// A new temporary id: `u` marks it, so no formal id is ever one.
fn temporary_id() -> String {
    format!("u{}", Uuid::now_v7().simple())
}

/// The subject the registry names for a code as a source prints it
/// (`LAS.P106-01`, `ENT.B101(LAS.F101)-02`): its class suffix dropped, each
/// code it names looked up exactly, merges followed. The codes the registry
/// lists must all name one subject; a code it does not list names none.
fn registry_subject(connection: &Connection, printed: &str) -> Result<Option<String>, DataError> {
    let printed = printed.trim();
    let printed = match printed.rsplit_once('-') {
        Some((code, class)) if class.bytes().all(|byte| byte.is_ascii_digit()) => code,
        _ => printed,
    };
    let mut subjects = BTreeSet::new();
    for code in crate::subscriptions::printed_codes(printed) {
        let subject: Option<String> = connection
            .query_row(
                "SELECT subject_id FROM subject_codes WHERE code=?1",
                [code],
                |row| row.get(0),
            )
            .optional()?;
        let subject = subject
            .map(|subject| {
                crate::course_query::follow_merges(subject, |id| {
                    connection
                        .query_row(
                            "SELECT merged_into FROM subjects WHERE id=?1",
                            [id],
                            |row| row.get::<_, Option<String>>(0),
                        )
                        .optional()
                        .map(Option::flatten)
                })
            })
            .transpose()?;
        subjects.extend(subject);
    }
    Ok((subjects.len() == 1)
        .then(|| subjects.into_iter().next())
        .flatten())
}

/// The codes stored sources print for an offering: the catalog's, the LMS
/// course's and the 教務 registration's.
fn printed_codes_of(
    connection: &Connection,
    year: i32,
    offering: &str,
) -> Result<Vec<String>, DataError> {
    let mut codes = Vec::new();
    for (sql, field) in [
        (
            "SELECT value FROM offerings WHERE id=?1 AND year=?2 AND deleted_at IS NULL",
            "code",
        ),
        (
            "SELECT value FROM lms_courses WHERE json_extract(value,'$.offeringId')=?1
             AND (json_extract(value,'$.year') IS NULL OR json_extract(value,'$.year')=?2)",
            "shortname",
        ),
        (
            "SELECT value FROM registrations WHERE json_extract(value,'$.offeringId')=?1
             AND ?2 IS NOT NULL",
            "code",
        ),
    ] {
        let mut statement = connection.prepare_cached(sql)?;
        let rows = statement
            .query_map(params![offering, year], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        for raw in rows {
            let Ok(value) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            if let Some(code) = value.get(field).and_then(Value::as_str) {
                let code = if field == "shortname" {
                    lms_course_code(code)
                } else {
                    code.to_owned()
                };
                if !code.is_empty() && !codes.contains(&code) {
                    codes.push(code);
                }
            }
        }
    }
    Ok(codes)
}

/// The formal id of an offering: the subject every code stored sources (and
/// `printed`, a code the caller holds) print for it names, when they agree
/// on one.
fn formal_of_offering(
    connection: &Connection,
    year: i32,
    offering: &str,
    printed: &[String],
) -> Result<Option<String>, DataError> {
    let mut subjects = BTreeSet::new();
    let mut codes = printed_codes_of(connection, year, offering)?;
    codes.extend(printed.iter().cloned());
    for code in codes {
        if let Some(subject) = registry_subject(connection, &code)? {
            subjects.insert(subject);
        }
    }
    Ok((subjects.len() == 1)
        .then(|| subjects.into_iter().next())
        .flatten()
        .map(|subject| formal_id(&subject, year, offering)))
}

/// The formal id the offering keys among `keys` name. Besides the codes
/// stored sources print for the offering, the codes the course's own LMS
/// courses print (`keys`' `lms:` keys) find its subject: a past year has no
/// catalog, but its LMS course still names its code.
fn formal_of_keys(
    connection: &Connection,
    keys: &[String],
    printed: Option<&str>,
) -> Result<Option<String>, DataError> {
    let mut codes: Vec<String> = printed.map(str::to_owned).into_iter().collect();
    for lms_id in keys.iter().filter_map(|key| key.strip_prefix("lms:")) {
        let Ok(lms_id) = lms_id.parse::<i64>() else {
            continue;
        };
        let mut statement = connection.prepare_cached(
            "SELECT json_extract(value,'$.shortname') FROM lms_courses
             WHERE json_extract(value,'$.lmsId')=?1",
        )?;
        let shortnames = statement
            .query_map([lms_id], |row| row.get::<_, Option<String>>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        codes.extend(
            shortnames
                .into_iter()
                .flatten()
                .map(|name| lms_course_code(&name)),
        );
    }
    let mut formal = BTreeSet::new();
    for key in keys {
        if let Some((year, offering)) = offering_of_key(key) {
            formal.extend(formal_of_offering(connection, year, offering, &codes)?);
        }
    }
    Ok((formal.len() == 1)
        .then(|| formal.into_iter().next())
        .flatten())
}

/// The year and offering of an `offering:` key.
fn offering_of_key(key: &str) -> Option<(i32, &str)> {
    let (year, offering) = key.strip_prefix("offering:")?.split_once(':')?;
    Some((year.parse().ok()?, offering))
}

/// Whether `id` is a course the person made: a course of their own, with no
/// offering of the school, whose row keeps its id. The person's copy of a
/// school course they edited (it has the offering) moves with that course.
fn is_manual_course(connection: &Connection, id: &str) -> Result<bool, DataError> {
    Ok(connection
        .query_row(
            "SELECT 1 FROM manual_courses
             WHERE id=?1 AND COALESCE(json_extract(value,'$.offeringId'),'')=''",
            [id],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// Gives every temporary course its formal id where the registry now names
/// its subject (`approach/course-id-merge` v2), keeping the old id as an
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
    // An edited school course whose id no key names (or no offering key
    // does) still names its offering in its own row.
    let edited: Vec<(String, Option<String>)> = {
        let mut statement = transaction.prepare(
            "SELECT id, json_extract(value,'$.termId') || ':' || json_extract(value,'$.offeringId')
             FROM manual_courses
             WHERE deleted_at IS NULL AND COALESCE(json_extract(value,'$.offeringId'),'')<>''",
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
             WHERE deleted_at IS NULL AND COALESCE(json_extract(value,'$.offeringId'),'')<>''",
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

/// The key a course made on a device keeps everywhere: its own id.
pub(crate) fn manual_key(id: &str) -> String {
    format!("manual:{id}")
}

/// An internal id another one absorbed.
fn internal_key(id: &str) -> String {
    format!("internal:{id}")
}

/// The internal id `key` names on this device.
pub(crate) fn lookup(connection: &Connection, key: &str) -> Result<Option<String>, DataError> {
    connection
        .query_row(
            "SELECT course_id FROM course_keys WHERE key=?1",
            [key],
            |row| row.get(0),
        )
        .optional()
        .map_err(DataError::from)
}

/// Every LMS course id with the internal id its key names.
pub(crate) fn lms_links(connection: &Connection) -> Result<HashMap<u64, String>, DataError> {
    let mut statement = connection
        .prepare_cached("SELECT key, course_id FROM course_keys WHERE key LIKE 'lms:%'")
        .map_err(DataError::from)?;
    let links = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(DataError::from)?
        .filter_map(|row| {
            row.map(|(key, id)| Some((key.strip_prefix("lms:")?.parse().ok()?, id)))
                .transpose()
        })
        .collect::<Result<_, _>>()
        .map_err(DataError::from)?;
    Ok(links)
}

/// The external keys of `course_id`, the most authoritative first: an
/// offering, then LMS, then 教務, then any other.
pub(crate) fn keys_of(connection: &Connection, course_id: &str) -> Result<Vec<String>, DataError> {
    let mut statement = connection
        .prepare_cached("SELECT key FROM course_keys WHERE course_id=?1")
        .map_err(DataError::from)?;
    let mut keys = statement
        .query_map([course_id], |row| row.get::<_, String>(0))
        .map_err(DataError::from)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(DataError::from)?;
    keys.sort_by_key(|key| (rank(key), key.clone()));
    Ok(keys)
}

fn rank(key: &str) -> u8 {
    match key.split_once(':').map(|(kind, _)| kind) {
        Some("offering") => 0,
        Some("lms") => 1,
        Some("kyomu") => 2,
        Some("manual") => 3,
        _ => 4,
    }
}

/// The internal id of the course `keys` name, given most authoritative
/// first. A key not seen yet is added for it; keys never move to another id
/// except when two ids turn out to be one course (see the module docs). No
/// key known mints a new id.
pub(crate) fn resolve(transaction: &Transaction<'_>, keys: &[String]) -> Result<String, DataError> {
    resolve_or(transaction, keys, None)
}

/// As `resolve`, with a code the source prints for the course (an LMS
/// shortname, a 教務 code), so a course the catalog does not list yet still
/// finds its subject.
pub(crate) fn resolve_printed(
    transaction: &Transaction<'_>,
    keys: &[String],
    printed: Option<&str>,
) -> Result<String, DataError> {
    resolve_with(transaction, keys, None, printed)
}

/// As `resolve`, but a course no key names yet takes `new_id` (a record's
/// own id, minted where it was made) instead of a new one.
pub(crate) fn resolve_or(
    transaction: &Transaction<'_>,
    keys: &[String],
    new_id: Option<&str>,
) -> Result<String, DataError> {
    resolve_with(transaction, keys, new_id, None)
}

fn resolve_with(
    transaction: &Transaction<'_>,
    keys: &[String],
    new_id: Option<&str>,
    printed: Option<&str>,
) -> Result<String, DataError> {
    if keys.is_empty() {
        return Err("a course needs at least one external key".into());
    }
    let mut found = Vec::new();
    for key in keys {
        found.push(lookup(transaction, key)?);
    }
    let mut manual = None;
    for id in found.iter().flatten() {
        if is_manual_course(transaction, id)? {
            manual = Some(id.clone());
            break;
        }
    }
    // A course the person made keeps its id; any other course of an
    // offering the registry knows is that offering's formal course.
    let formal = match manual {
        Some(_) => None,
        None => formal_of_keys(transaction, keys, printed)?,
    };
    if let Some(formal) = formal {
        let mut absorbed = BTreeSet::new();
        for (key, known) in keys.iter().zip(&found) {
            match known {
                None => insert(transaction, key, &formal)?,
                // Two subjects of the registry are never merged.
                Some(other) if *other != formal && is_formal(other) => {
                    log::warn!(target: "app_core::data", "A key names two formal courses");
                }
                Some(other) if *other != formal => {
                    if absorbed.insert(other.clone()) {
                        absorb(transaction, other, &formal)?;
                    }
                }
                Some(_) => {}
            }
        }
        return Ok(formal);
    }
    // The person's course, else a formal one, else the first a key names.
    let survivor = manual.or_else(|| found.iter().flatten().find(|id| is_formal(id)).cloned());
    let Some(course_id) = survivor.or_else(|| found.iter().flatten().next().cloned()) else {
        let course_id = new_id.map_or_else(temporary_id, str::to_owned);
        for key in keys {
            insert(transaction, key, &course_id)?;
        }
        return Ok(course_id);
    };
    let mut absorbed = BTreeSet::new();
    for (key, known) in keys.iter().zip(&found) {
        match known {
            None => insert(transaction, key, &course_id)?,
            Some(other)
                if *other != course_id
                    && (is_formal(other) || is_manual_course(transaction, other)?) =>
            {
                log::warn!(target: "app_core::data", "A key names two courses that keep their ids");
            }
            Some(other) if *other != course_id => {
                if absorbed.insert(other.clone()) {
                    absorb(transaction, other, &course_id)?;
                }
            }
            Some(_) => {}
        }
    }
    Ok(course_id)
}

fn insert(transaction: &Transaction<'_>, key: &str, course_id: &str) -> Result<(), DataError> {
    transaction
        .execute(
            "INSERT INTO course_keys(key, course_id, updated_at) VALUES (?1, ?2, ?3)",
            params![key, course_id, now()],
        )
        .map_err(DataError::from)?;
    Ok(())
}

/// Local records that name a course, with the field that names it.
const COURSE_REFERENCES: &[(&str, &str)] = &[
    ("manual_memberships", "courseId"),
    ("plan_items", "courseId"),
    ("intensive_schedules", "courseId"),
    ("schedule_overrides", "courseId"),
    ("course_overrides", "courseId"),
    ("memberships", "courseId"),
    ("assignments", "courseId"),
    ("lms_items", "courseId"),
    ("exams", "courseId"),
];

/// Moves everything that named `from` to `into`: its keys, and the local
/// records above. A schedule override's target key starts with the course
/// id. Records keep their revision: what they mean did not change, and
/// synced copies name the course by external key.
fn absorb(transaction: &Transaction<'_>, from: &str, into: &str) -> Result<(), DataError> {
    transaction
        .execute(
            "UPDATE course_keys SET course_id=?2, updated_at=?3 WHERE course_id=?1",
            params![from, into, now()],
        )
        .map_err(DataError::from)?;
    transaction
        .execute(
            "INSERT OR REPLACE INTO course_keys(key, course_id, updated_at) VALUES (?1, ?2, ?3)",
            params![internal_key(from), into, now()],
        )
        .map_err(DataError::from)?;
    let prefix = format!("{from}-");
    for (table, field) in COURSE_REFERENCES {
        let rows: Vec<(String, String)> = {
            let mut statement = transaction
                .prepare(&format!(
                    "SELECT id, value FROM {table}
                     WHERE json_extract(value, '$.{field}')=?1
                        OR json_extract(value, '$.targetKey') LIKE ?2 || '%'"
                ))
                .map_err(DataError::from)?;
            let rows = statement
                .query_map(params![from, prefix], |row| Ok((row.get(0)?, row.get(1)?)))
                .map_err(DataError::from)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(DataError::from)?;
            rows
        };
        for (id, raw) in rows {
            let mut value: Value = serde_json::from_str(&raw)
                .map_err(|_| DataError::storage(format!("{table} contains invalid JSON")))?;
            if value.get(*field).and_then(Value::as_str) == Some(from) {
                value[*field] = into.into();
            }
            if let Some(rest) = value
                .get("targetKey")
                .and_then(Value::as_str)
                .and_then(|key| key.strip_prefix(&prefix))
            {
                value["targetKey"] = format!("{into}-{rest}").into();
            }
            let hash = content_hash(&content_value(&value))?;
            transaction
                .execute(
                    &format!("UPDATE {table} SET value=?2, hash=?3 WHERE id=?1"),
                    params![id, serde_json::to_string(&value)?, hash],
                )
                .map_err(DataError::from)?;
            index_overlay_columns(transaction, Some((table, &id)))?;
        }
    }
    transaction
        .execute(
            "UPDATE plan_items SET course_id=?2 WHERE course_id=?1",
            params![from, into],
        )
        .map_err(DataError::from)?;
    move_edited_course(transaction, from, into)?;
    log::info!(target: "app_core::data", "Merged two ids of one course");
    Ok(())
}

/// The person's copy of a school course they edited is kept under the
/// course's id, so it moves with the course: the copy goes to `into` with its
/// revision and content (another device that settles writes the same), and
/// the copy under `from` becomes a tombstone, so cloud copies drop it too.
fn move_edited_course(
    transaction: &Transaction<'_>,
    from: &str,
    into: &str,
) -> Result<(), DataError> {
    let stored: Option<String> = transaction
        .query_row(
            "SELECT value FROM manual_courses WHERE id=?1 AND deleted_at IS NULL
             AND COALESCE(json_extract(value,'$.offeringId'),'')<>''",
            [from],
            |row| row.get(0),
        )
        .optional()?;
    let Some(stored) = stored else {
        return Ok(());
    };
    let mut value: Value = serde_json::from_str(&stored)
        .map_err(|_| DataError::storage("manual_courses contains invalid JSON"))?;
    let present = transaction
        .query_row(
            "SELECT 1 FROM manual_courses WHERE id=?1 AND deleted_at IS NULL",
            [into],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    if !present {
        let mut moved = value.clone();
        moved["id"] = into.into();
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
    value["rev"] = (value["rev"].as_u64().unwrap_or(0) + 1).into();
    value["updatedAt"] = timestamp.clone().into();
    value["updatedBy"] = device.into();
    value["deletedAt"] = timestamp.into();
    upsert_row(transaction, "manual_courses", &value, true)?;
    Ok(())
}

/// Fills `course_keys` from `identity_map`, the identity map of user.db
/// format 1: the course id each source and offering resolved to. An id stays
/// the course's id; when the old map gave one offering two ids (it rewrote
/// ids, so it rarely does), the canonical `{year}-{offering}` one keeps the
/// key and the other is absorbed into it.
pub(super) fn migrate_identity_map(
    transaction: &Transaction<'_>,
    identity_map: &str,
) -> Result<(), DataError> {
    let mut rows: Vec<(String, String, i32, String, Option<String>)> = {
        let mut statement = transaction.prepare(&format!(
            "SELECT provider, external_id, academic_year, course_id, offering_id
             FROM {identity_map}"
        ))?;
        let rows = statement
            .query_map([], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };
    // Canonical ids first, so an offering key goes to `{year}-{offering}`.
    rows.sort_by_key(|(_, _, year, course_id, offering)| {
        let canonical = offering
            .as_deref()
            .is_some_and(|offering| *course_id == format!("{year}-{offering}"));
        (!canonical, course_id.clone())
    });
    for (provider, external, year, course_id, offering) in rows {
        let source = match provider.as_str() {
            "lms" => Some(lms_key(&external)),
            "kyomu" => Some(kyomu_key(year, &external)),
            _ => None,
        };
        let offering = offering.and_then(|offering| offering_key(year, &offering));
        for key in offering.iter().chain(&source) {
            match lookup(transaction, key)? {
                None => insert(transaction, key, &course_id)?,
                Some(known) if known != course_id => absorb(transaction, &course_id, &known)?,
                Some(_) => {}
            }
        }
    }
    Ok(())
}

/// Every course made on this device is known by its own id, and by its
/// offering when no other course holds that key (user.db format 1 kept no
/// keys for them).
pub(super) fn key_manual_courses(transaction: &Transaction<'_>) -> Result<(), DataError> {
    transaction
        .execute(
            "INSERT OR IGNORE INTO course_keys(key, course_id, updated_at)
             SELECT 'manual:' || id, id, ?1 FROM manual_courses",
            [now()],
        )
        .map_err(DataError::from)?;
    for row in read_rows(transaction, "manual_courses")? {
        let Some(id) = row.get("id").and_then(Value::as_str) else {
            continue;
        };
        let year = row
            .get("termId")
            .and_then(Value::as_str)
            .and_then(|term| term.get(..4))
            .and_then(|year| year.parse().ok());
        let key = year
            .zip(row.get("offeringId").and_then(Value::as_str))
            .and_then(|(year, offering)| offering_key(year, offering));
        if let Some(key) = key {
            transaction
                .execute(
                    "INSERT OR IGNORE INTO course_keys(key, course_id, updated_at)
                     VALUES (?1, ?2, ?3)",
                    params![key, id, now()],
                )
                .map_err(DataError::from)?;
        }
    }
    Ok(())
}

/// The fields of a synced user record that name a course.
fn course_fields(table: &str) -> &'static [&'static str] {
    match table {
        "manual_memberships"
        | "plan_items"
        | "intensive_schedules"
        | "schedule_overrides"
        | "course_overrides" => &["courseId"],
        _ => &[],
    }
}

/// The reference a synced copy names `course_id` by: a formal id as it is,
/// else its most authoritative external key, or the id itself when it has
/// none (a course made on a device is known by its own id).
fn external_of(connection: &Connection, course_id: &str) -> Result<String, DataError> {
    // A formal id is the same on every device (`synced-records-use-course-keys` v2).
    if is_formal(course_id) {
        return Ok(course_id.to_owned());
    }
    Ok(keys_of(connection, course_id)?
        .into_iter()
        .find(|key| !key.starts_with("internal:"))
        .unwrap_or_else(|| course_id.to_owned()))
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
            if lookup(transaction, &key)?.is_none() {
                insert(transaction, &key, reference)?;
            }
        }
        return Ok(reference.to_owned());
    }
    let (kind, rest) = reference.split_once(':').unwrap_or_default();
    if matches!(kind, "offering" | "lms" | "kyomu" | "catalog") && !rest.is_empty() {
        return resolve(transaction, &[reference.to_owned()]);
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
/// (`approach/synced-records-use-course-keys`).
pub(crate) fn to_synced(
    connection: &Connection,
    table: &str,
    row: &mut Value,
) -> Result<(), DataError> {
    for field in course_fields(table) {
        let Some(id) = row.get(*field).and_then(Value::as_str).map(str::to_owned) else {
            continue;
        };
        let external = external_of(connection, &id)?;
        replace_reference(row, field, &id, &external);
    }
    Ok(())
}

/// A synced copy of `row` as this device stores it: course references by
/// internal id. A course made on another device also gets its own key.
pub(crate) fn from_synced(
    transaction: &Transaction<'_>,
    table: &str,
    row: &mut Value,
) -> Result<(), DataError> {
    if table == "manual_courses" {
        if let Some(id) = row.get("id").and_then(Value::as_str) {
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
    for field in course_fields(table) {
        let Some(reference) = row.get(*field).and_then(Value::as_str).map(str::to_owned) else {
            continue;
        };
        let internal = internal_of(transaction, &reference)?;
        replace_reference(row, field, &reference, &internal);
    }
    Ok(())
}

/// Writes `to` into `field`, and into a schedule override's target key,
/// which starts with the course it marks.
fn replace_reference(row: &mut Value, field: &str, from: &str, to: &str) {
    if from == to {
        return;
    }
    row[field] = to.into();
    let prefix = format!("{from}-");
    if let Some(rest) = row
        .get("targetKey")
        .and_then(Value::as_str)
        .and_then(|key| key.strip_prefix(&prefix))
    {
        row["targetKey"] = format!("{to}-{rest}").into();
    }
}
