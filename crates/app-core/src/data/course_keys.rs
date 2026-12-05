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
mod references;
mod registry;
mod settlement;
mod synced;

use registry::formal_of_keys;
use settlement::move_edited_course;
pub(crate) use settlement::settle;
pub(super) use synced::external_of;
pub(crate) use synced::{from_synced, to_synced};

use super::*;
use std::collections::HashMap;

/// The key of a catalog offering, when `offering` is a 9-digit offering id.
pub(crate) fn offering_key(year: i32, offering: &str) -> Option<String> {
    ((1000..=9999).contains(&year)
        && offering.len() == 9
        && offering.bytes().all(|byte| byte.is_ascii_digit()))
    .then(|| format!("offering:{year}:{offering}"))
}

/// The key used by the catalog, including offerings without a school-wide ID.
pub(super) fn catalog_key(year: i32, offering: &str) -> String {
    offering_key(year, offering).unwrap_or_else(|| format!("catalog:{year}:{offering}"))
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

/// Moves the course's keys and local references to the id that absorbs it.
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
    references::move_local(transaction, from, into)?;
    move_edited_course(transaction, from, into)?;
    // References moved by their JSON; the columns overlays are found by follow.
    index_overlay_columns(transaction, None)?;
    log::info!(target: "app_core::data", "Merged two ids of one course");
    Ok(())
}
