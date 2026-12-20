//! Merged courses (`approach/single-commit-path-events`).
//!
//! A course merges its LMS rows, its catalog offering and the person's own
//! course record. Its rooms are the catalog's, as the syllabus prints them.
//! The merge runs inside the transaction that writes one of those sources, for
//! the courses that write touched only, and its rows land in `merged_rows`;
//! reads take them as they are. A course's rows are its merged record and the
//! memberships and terms its LMS quarters imply. The school timetable is built
//! first. Draft descriptions then supply courses or quarters that have only a
//! personal plan.
use super::*;
use app_rules::merge::courses::{merged_rows, Sources};
use app_rules::workspace::course_ids;
use app_rules::workspace::records::{array, normalize_optional_nulls, text_or_empty as text};
use rusqlite::hooks::Action;
use std::collections::{BTreeMap, HashMap};

/// A row a transaction inserted, updated or deleted, as the update hook
/// reported it.
pub(super) type Touched = (Action, String, i64);

/// Tables a course merges.
const SOURCES: &[&str] = &[
    "lms_courses",
    "offerings",
    "manual_courses",
    "manual_memberships",
    "plan_items",
    "course_keys",
    "settings",
];

/// The derivation saved in `merge_state`, rebuilt after the rules change.
const PROJECTION_VERSION: i64 = 6;

/// What every merged course is computed with from the settings rows: the
/// teaching periods. Read before and after a write that touched settings;
/// only a change of these merges every course again.
///
/// The content language is not one. A merged course keeps its titles and
/// instructors in both languages (`names`) and every view picks them in the
/// language it reads with (`DataStore::view_from`), so switching it merges
/// nothing: the text a merge picked is never shown. A room has one name.
#[derive(PartialEq)]
pub(super) struct Inputs(Vec<Value>);

impl Inputs {
    pub(super) fn read(connection: &Connection) -> Result<Self, DataError> {
        let mut inputs = Vec::new();
        for (key, pointers) in [("academicProfile", &["/teachingPeriods"][..])] {
            let value = read_setting(connection, key)?;
            for pointer in pointers {
                inputs.push(
                    value
                        .as_ref()
                        .and_then(|value| value.pointer(pointer))
                        .cloned()
                        .unwrap_or(Value::Null),
                );
            }
        }
        Ok(Self(inputs))
    }
}

/// Merges again the courses `touched` rows feed, in the writing transaction;
/// `before` are the settings inputs the transaction started from.
pub(super) fn refresh(
    transaction: &Transaction<'_>,
    touched: &[Touched],
    before: &Inputs,
) -> Result<(), DataError> {
    if !built(transaction)? {
        return rebuild(transaction);
    }
    let mut ids = BTreeSet::new();
    let mut rows: BTreeMap<&str, Vec<i64>> = BTreeMap::new();
    for (action, table, rowid) in touched {
        if !SOURCES.contains(&table.as_str()) {
            continue;
        }
        // A deleted row cannot be read back to name its course, and a key
        // that moved may move many: merge everything.
        if *action == Action::SQLITE_DELETE
            || (table == "course_keys" && *action == Action::SQLITE_UPDATE)
        {
            return rebuild(transaction);
        }
        rows.entry(table.as_str()).or_default().push(*rowid);
    }
    if rows.remove("settings").is_some() && Inputs::read(transaction)? != *before {
        return rebuild(transaction);
    }
    for (table, rowids) in rows {
        for rowid in rowids {
            if table == "course_keys" {
                let course: Option<String> = transaction
                    .query_row(
                        "SELECT course_id FROM course_keys WHERE rowid=?1",
                        [rowid],
                        |row| row.get(0),
                    )
                    .optional()?;
                ids.extend(course);
                continue;
            }
            let raw: Option<String> = transaction
                .query_row(
                    &format!("SELECT value FROM {table} WHERE rowid=?1"),
                    [rowid],
                    |row| row.get(0),
                )
                .optional()?;
            let Some(value) = raw.and_then(|raw| serde_json::from_str::<Value>(&raw).ok()) else {
                continue;
            };
            ids.extend(courses_fed_by(transaction, table, &value)?);
        }
    }
    if ids.is_empty() {
        return Ok(());
    }
    merge(transaction, Some(&ids))
}

/// Merges every course again, e.g. after the caches were emptied.
pub(super) fn rebuild(transaction: &Transaction<'_>) -> Result<(), DataError> {
    merge(transaction, None)?;
    // A current marker has no change to publish with the rebuilt rows.
    if built(transaction)? {
        return Ok(());
    }
    transaction.execute("DELETE FROM merge_state", [])?;
    transaction.execute(
        "INSERT INTO merge_state(built) VALUES (?1)",
        [PROJECTION_VERSION],
    )?;
    Ok(())
}

fn built(connection: &Connection) -> Result<bool, DataError> {
    Ok(connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM merge_state WHERE built=?1)",
        [PROJECTION_VERSION],
        |row| row.get(0),
    )?)
}

/// The internal ids of the courses a source row feeds.
fn courses_fed_by(
    transaction: &Transaction<'_>,
    table: &str,
    value: &Value,
) -> Result<Vec<String>, DataError> {
    let keyed = |key: Option<String>| -> Result<Option<String>, DataError> {
        key.map_or(Ok(None), |key| course_keys::lookup(transaction, &key))
    };
    let year_of = |value: &Value, field: &str| -> Option<i32> {
        value
            .get(field)
            .and_then(Value::as_i64)
            .map(|year| year as i32)
            .or_else(|| {
                text(value, "termId")
                    .get(..4)
                    .and_then(|year| year.parse().ok())
            })
    };
    let mut ids = Vec::new();
    match table {
        "lms_courses" => ids.extend(lms_course_id(transaction, value)?),
        "offerings" => {
            let offering = text(value, "id");
            let year = year_of(value, "year")
                .or_else(|| offering.get(..4).and_then(|year| year.parse().ok()));
            ids.extend(keyed(
                year.filter(|_| !offering.is_empty())
                    .map(|year| course_ids::catalog_key(year, offering)),
            )?);
        }
        "manual_courses" if app_rules::merge::drafts::is_description(value) => {
            ids.extend(catalog_drafts::course_id(transaction, value)?);
        }
        "plan_items" => ids.extend(catalog_drafts::course_id(transaction, value)?),
        "manual_courses" => {
            ids.push(text(value, "id").to_owned());
            ids.extend(keyed(year_of(value, "year").and_then(|year| {
                course_ids::offering_key(year, text(value, "offeringId"))
            }))?);
        }
        _ => ids.push(text(value, "courseId").to_owned()),
    }
    ids.retain(|id| !id.is_empty());
    Ok(ids)
}

/// The course an LMS row is: the one its LMS key names, given a key when it
/// has none yet (rows stored before course keys).
fn lms_course_id(transaction: &Transaction<'_>, lms: &Value) -> Result<Option<String>, DataError> {
    let Some(lms_id) = lms["lmsId"].as_u64() else {
        return Ok(None);
    };
    let year = lms["year"]
        .as_i64()
        .map(|year| year as i32)
        .unwrap_or_else(|| app_infra::clock::now().year());
    resolve_course_id(
        transaction,
        "lms",
        &lms_id.to_string(),
        year,
        lms["offeringId"].as_str(),
        lms["shortname"].as_str(),
    )
    .map(Some)
}

/// Merges the courses `ids` names, or every course, and replaces their rows.
fn merge(transaction: &Transaction<'_>, ids: Option<&BTreeSet<String>>) -> Result<(), DataError> {
    let wanted = |id: &str| ids.is_none_or(|ids| ids.contains(id));
    let saved = editable_rows(transaction, "manual_courses", "", [])?;
    let manual: Vec<_> = saved
        .iter()
        .filter(|row| {
            !app_rules::merge::drafts::is_description(row)
                && row["deletedAt"].is_null()
                && wanted(text(row, "id"))
        })
        .cloned()
        .collect();
    let mut lms_courses = Vec::new();
    for lms in read_visible_rows(transaction, "lms_courses")? {
        if lms_course_id(transaction, &lms)?.is_some_and(|id| wanted(&id)) {
            lms_courses.push(lms);
        }
    }
    let mut workspace = empty_workspace();
    DataStore::settings_into(transaction, &mut workspace)?;
    let mut lms_choices = read_visible_rows(transaction, "manual_memberships")?;
    lms_choices.retain(|row| wanted(text(row, "courseId")));
    let memberships = lms_choices
        .iter()
        .filter(|row| app_rules::schedule::lms_placements::hides_lms_timetable(row, &lms_choices))
        .cloned()
        .collect();
    let mut plans = read_rows(transaction, "plan_items")?;
    plans.retain(|row| row["deletedAt"].is_null());
    catalog_drafts::project_plan_courses(transaction, &mut plans)?;
    plans.retain(|row| wanted(text(row, "courseId")));
    workspace["memberships"] = Value::Array(memberships);
    workspace["terms"] = json!([]);
    workspace["courses"] = Value::Array(manual);
    let mut lms_links = BTreeMap::new();
    for lms in &lms_courses {
        if let (Some(lms_id), Some(id)) = (lms["lmsId"].as_u64(), lms_course_id(transaction, lms)?)
        {
            lms_links.insert(lms_id, id);
        }
    }
    let mut offering_ids: BTreeSet<&str> = lms_courses
        .iter()
        .map(|lms| text(lms, "offeringId"))
        .collect();
    offering_ids.extend(
        array(&workspace, "courses")
            .iter()
            .map(|course| text(course, "offeringId")),
    );
    offering_ids.extend(plans.iter().map(|plan| text(plan, "offeringId")));
    offering_ids.remove("");
    let catalog = offerings_by_id(transaction, offering_ids)?;
    let rows = merged_rows(Sources {
        workspace,
        descriptions: &saved,
        plans: &plans,
        lms_courses: &lms_courses,
        lms_links,
        catalog: &catalog,
    })?;
    // Only rows that changed are written, so a merge that finds the same
    // courses commits nothing and announces nothing.
    let mut stored: HashMap<(String, String), (String, String)> = HashMap::new();
    {
        let mut statement = transaction.prepare_cached(match ids {
            None => "SELECT kind, ord, course_id, value FROM merged_rows WHERE ?1 IS NULL",
            Some(_) => "SELECT kind, ord, course_id, value FROM merged_rows WHERE course_id=?1",
        })?;
        let mut keep = |course: Option<&str>| -> Result<(), DataError> {
            let found = statement
                .query_map([course], |row| {
                    Ok(((row.get(0)?, row.get(1)?), (row.get(2)?, row.get(3)?)))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            stored.extend(found);
            Ok(())
        };
        match ids {
            None => keep(None)?,
            Some(ids) => {
                for id in ids {
                    keep(Some(id))?;
                }
            }
        }
    }
    let mut insert = transaction.prepare_cached(
        "INSERT OR REPLACE INTO merged_rows(kind, ord, course_id, value) VALUES (?1, ?2, ?3, ?4)",
    )?;
    for row in rows {
        let key = (row.kind.to_owned(), row.order);
        let merged = (row.course_id, row.value);
        if stored.remove(&key).is_some_and(|old| old == merged) {
            continue;
        }
        insert.execute(params![row.kind, key.1, merged.0, merged.1])?;
    }
    let mut delete =
        transaction.prepare_cached("DELETE FROM merged_rows WHERE kind=?1 AND ord=?2")?;
    for ((kind, order), _) in stored {
        delete.execute(params![kind, order])?;
    }
    Ok(())
}

/// The merged rows of one kind, in merge order.
pub(super) fn read(connection: &Connection, kind: &str) -> Result<Vec<Value>, DataError> {
    let mut statement =
        connection.prepare_cached("SELECT value FROM merged_rows WHERE kind=?1 ORDER BY ord")?;
    let rows = statement
        .query_map([kind], |row| row.get::<_, String>(0))?
        .map(|raw| {
            serde_json::from_str(&raw?)
                .map_err(|_| DataError::storage("merged_rows contains invalid JSON"))
        })
        .collect();
    rows
}

/// The visible catalog offerings `ids` name, by id.
pub(super) fn offerings_by_id<'a>(
    connection: &Connection,
    ids: impl IntoIterator<Item = &'a str>,
) -> Result<HashMap<String, Value>, DataError> {
    let mut statement = connection
        .prepare_cached("SELECT value FROM offerings WHERE id = ?1 AND missing_since IS NULL")?;
    let mut catalog = HashMap::new();
    for id in ids {
        let Some(raw) = statement
            .query_row([id], |row| row.get::<_, String>(0))
            .optional()?
        else {
            continue;
        };
        let mut offering: Value = serde_json::from_str(&raw)
            .map_err(|_| DataError::storage("offerings contains invalid JSON"))?;
        normalize_optional_nulls(&mut offering);
        catalog.insert(id.to_owned(), offering);
    }
    Ok(catalog)
}
