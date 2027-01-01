//! Merged courses (`approach/single-commit-path-events`).
//!
//! A course merges its LMS rows, its catalog offering and the person's own
//! course record. Its rooms are the catalog's, as the syllabus prints them.
//! The merge runs inside the transaction that writes one of those sources, for
//! the courses that write touched only, and its rows land in `merged_courses`,
//! `merged_memberships` and `merged_terms`; reads take them as they are. A
//! course's rows are its merged record and the memberships and terms its LMS
//! quarters imply. The school timetable is built
//! first. Draft descriptions then supply courses or quarters that have only a
//! personal plan.
use super::record::{record, select, upsert, Record};
use super::user_tables::{all, editable};
use super::versioned::{listed, records};
use super::views::StoredSettings;
use super::*;
use app_rules::merge::courses::{merged as merge_sources, CourseTerm, Placed, Sources};
use app_rules::schedule::lms_placements::hides_lms_timetable;
use app_rules::workspace::contracts::{Course, Membership, Offering, PlanItem};
use app_rules::workspace::course_ids;
use app_rules::workspace::periods::teaching_periods;
use app_rules::workspace::school_records::LmsCourseRecord;
use rusqlite::hooks::Action;
use std::collections::{BTreeMap, HashMap};

/// A row a transaction inserted, updated or deleted, as the update hook
/// reported it.
pub(super) type Touched = (Action, String, i64);

/// A merged course at its place, with the baseline a form edits it from.
#[derive(PartialEq)]
pub(super) struct MergedCourse {
    place: String,
    edit_version: Option<String>,
    course: Course,
}

record!(MergedCourse in "merged_courses" by "place" { place, edit_version, course: flatten });

#[derive(PartialEq)]
pub(super) struct MergedMembership {
    place: String,
    membership: Membership,
}

record!(MergedMembership in "merged_memberships" by "place" { place, membership: flatten });

#[derive(PartialEq)]
pub(super) struct MergedTerm {
    place: String,
    course_id: String,
    term: String,
}

record!(MergedTerm in "merged_terms" by "place" { place, course_id, term });

/// A row a merge writes.
trait Merged: Record + PartialEq {
    /// The column that names the course it is of.
    const COURSE: &'static str;
    fn place(&self) -> &str;
}

impl Merged for MergedCourse {
    const COURSE: &'static str = "id";
    fn place(&self) -> &str {
        &self.place
    }
}

impl Merged for MergedMembership {
    const COURSE: &'static str = "course_id";
    fn place(&self) -> &str {
        &self.place
    }
}

impl Merged for MergedTerm {
    const COURSE: &'static str = "course_id";
    fn place(&self) -> &str {
        &self.place
    }
}

impl From<Placed<Course>> for MergedCourse {
    fn from(Placed { order, row: mut course }: Placed<Course>) -> Self {
        Self {
            place: order,
            edit_version: course.meta.edit_version.take(),
            course,
        }
    }
}

impl From<Placed<Membership>> for MergedMembership {
    fn from(Placed { order, row }: Placed<Membership>) -> Self {
        Self { place: order, membership: row }
    }
}

impl From<Placed<CourseTerm>> for MergedTerm {
    fn from(Placed { order, row }: Placed<CourseTerm>) -> Self {
        Self {
            place: order,
            course_id: row.course_id,
            term: row.term,
        }
    }
}

const IN_ORDER: &str = "ORDER BY t.place";

/// Tables a course merges.
const SOURCES: &[&str] = &[
    "lms_courses",
    "offerings",
    "manual_courses",
    "manual_memberships",
    "plan_items",
    "course_keys",
    "synced_settings",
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
pub(super) struct Inputs {
    /// As stored.
    teaching_periods: Option<Value>,
}

impl Inputs {
    pub(super) fn read(connection: &Connection) -> Result<Self, DataError> {
        let mut profile = read_setting(connection, "academicProfile")?;
        let teaching_periods = profile
            .as_mut()
            .and_then(|profile| profile.get_mut("teachingPeriods"));
        let teaching_periods = teaching_periods.map(Value::take);
        Ok(Self {
            teaching_periods: teaching_periods.filter(|periods| !periods.is_null()),
        })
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
    if rows.remove("synced_settings").is_some() && Inputs::read(transaction)? != *before {
        return rebuild(transaction);
    }
    for (table, rowids) in rows {
        for rowid in rowids {
            ids.extend(courses_fed_by(transaction, table, rowid)?);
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
    transaction.execute("INSERT INTO merge_state(built) VALUES (?1)", [PROJECTION_VERSION])?;
    Ok(())
}

fn built(connection: &Connection) -> Result<bool, DataError> {
    Ok(connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM merge_state WHERE built=?1)",
        [PROJECTION_VERSION],
        |row| row.get(0),
    )?)
}

/// The internal ids of the courses the row `rowid` of a source feeds.
fn courses_fed_by(
    transaction: &Transaction<'_>,
    table: &str,
    rowid: i64,
) -> Result<Vec<String>, DataError> {
    let named =
        |key: Option<String>| key.map_or(Ok(None), |key| course_keys::lookup(transaction, &key));
    let this = "WHERE t.rowid=?1";
    let mut ids = Vec::new();
    match table {
        "course_keys" => {
            let sql = "SELECT course_id FROM course_keys WHERE rowid=?1";
            let course = transaction.query_row(sql, [rowid], |row| row.get(0));
            ids.extend(course.optional()?);
        }
        "lms_courses" => {
            for lms in records::<LmsCourseRecord>(transaction, this, [rowid])? {
                ids.push(course_of_lms(transaction, &lms)?);
            }
        }
        "offerings" => {
            let mut statement =
                transaction.prepare_cached("SELECT year,id FROM offerings WHERE row_id=?1")?;
            let key = statement
                .query_row([rowid], |row| {
                    Ok(course_ids::catalog_key(row.get(0)?, &row.get::<_, String>(1)?))
                })
                .optional()?;
            ids.extend(named(key)?);
        }
        "manual_courses" => {
            for course in select::<Course>(transaction, this, [rowid])? {
                if course.is_description() {
                    ids.extend(catalog_drafts::course_described(transaction, &course)?);
                } else {
                    ids.extend(named(course.offering_key())?);
                    ids.push(course.meta.id);
                }
            }
        }
        "manual_memberships" => {
            let chosen = select::<Membership>(transaction, this, [rowid])?;
            ids.extend(chosen.into_iter().map(|row| row.course_id));
        }
        "plan_items" => {
            for plan in select::<PlanItem>(transaction, this, [rowid])? {
                ids.extend(catalog_drafts::course_of_plan(transaction, &plan)?);
            }
        }
        _ => {}
    }
    ids.retain(|id| !id.is_empty());
    Ok(ids)
}

/// The course an LMS row is: the one its LMS key names, given a key when it
/// has none yet (rows stored before course keys).
fn course_of_lms(
    transaction: &Transaction<'_>,
    lms: &LmsCourseRecord,
) -> Result<String, DataError> {
    resolve_course_id(
        transaction,
        "lms",
        &lms.lms_id.to_string(),
        lms.year.unwrap_or_else(|| app_infra::clock::now().year()),
        lms.offering_id.as_deref(),
        Some(&lms.shortname),
    )
}

/// Merges the courses `ids` names, or every course, and replaces their rows.
fn merge(transaction: &Transaction<'_>, ids: Option<&BTreeSet<String>>) -> Result<(), DataError> {
    let wanted = |id: &str| ids.is_none_or(|ids| ids.contains(id));

    let saved: Vec<Course> = editable(transaction)?;
    let own = saved.iter().filter(|course| {
        !course.is_description() && !course.is_deleted() && wanted(&course.meta.id)
    });
    let own: Vec<_> = own.cloned().collect();

    let mut choices: Vec<Membership> = all(transaction)?;
    choices.retain(|row| wanted(&row.course_id));
    let hidden = choices
        .iter()
        .filter(|row| hides_lms_timetable(row, &choices));
    let hidden = hidden.cloned().collect();

    let mut plans: Vec<PlanItem> = all(transaction)?;
    plans.retain(|plan| !plan.is_deleted());
    catalog_drafts::project_plan_courses(transaction, &mut plans)?;
    plans.retain(|plan| wanted(plan.course_id.as_deref().unwrap_or_default()));

    let mut lms_courses = Vec::new();
    let mut lms_links = BTreeMap::new();
    for lms in listed::<LmsCourseRecord>(transaction)? {
        let id = course_of_lms(transaction, &lms)?;
        if wanted(&id) {
            lms_links.insert(lms.lms_id, id);
            lms_courses.push(lms);
        }
    }

    let of_lms = lms_courses.iter().map(|lms| &lms.offering_id);
    let of_own = own.iter().map(|course| &course.offering_id);
    let of_plans = plans.iter().map(|plan| &plan.offering_id);
    let offerings = of_lms.chain(of_own).chain(of_plans).flatten();
    let offerings: BTreeSet<&str> = offerings.map(String::as_str).collect();
    let catalog = offerings_by_id(transaction, offerings)?;

    let settings = StoredSettings::read_own(transaction)?.workspace()?;
    let merged = merge_sources(Sources {
        language: settings.settings.language(),
        teaching: teaching_periods(&settings)?,
        own,
        hidden,
        descriptions: &saved,
        plans: &plans,
        lms_courses: &lms_courses,
        lms_links,
        catalog: &catalog,
    })?;
    let courses = merged.courses.into_iter().map(MergedCourse::from);
    replace(transaction, ids, courses)?;
    let memberships = merged.memberships.into_iter().map(MergedMembership::from);
    replace(transaction, ids, memberships)?;
    replace(transaction, ids, merged.terms.into_iter().map(MergedTerm::from))
}

/// Replaces the merged rows of the courses `ids`, or of every course. Only rows
/// that changed are written, so a merge that finds the same courses commits
/// nothing and announces nothing.
fn replace<R: Merged>(
    transaction: &Transaction<'_>,
    ids: Option<&BTreeSet<String>>,
    merged: impl Iterator<Item = R>,
) -> Result<(), DataError> {
    let mut stored: Vec<R> = Vec::new();
    match ids {
        None => stored = select(transaction, "", [])?,
        Some(ids) => {
            let of_course = format!("WHERE t.{}=?1", R::COURSE);
            for id in ids {
                stored.extend(select::<R>(transaction, &of_course, [id])?);
            }
        }
    }
    let stored = stored.into_iter();
    let mut stored: HashMap<String, R> = stored.map(|row| (row.place().to_owned(), row)).collect();
    for row in merged {
        if stored.remove(row.place()).as_ref() != Some(&row) {
            upsert(transaction, &row)?;
        }
    }
    let mut delete =
        transaction.prepare_cached(&format!("DELETE FROM {} WHERE place=?1", R::TABLE))?;
    for place in stored.keys() {
        delete.execute([place])?;
    }
    Ok(())
}

/// The merged courses, in merge order.
pub(super) fn courses(connection: &Connection) -> Result<Vec<Course>, DataError> {
    let merged = select::<MergedCourse>(connection, IN_ORDER, [])?.into_iter();
    let courses = merged.map(|MergedCourse { edit_version, mut course, .. }| {
        course.meta.edit_version = edit_version;
        course
    });
    Ok(courses.collect())
}

/// The memberships the LMS quarters of the merged courses imply, in merge order.
pub(super) fn memberships(connection: &Connection) -> Result<Vec<Membership>, DataError> {
    let merged = select::<MergedMembership>(connection, IN_ORDER, [])?;
    Ok(merged.into_iter().map(|row| row.membership).collect())
}

/// The terms the LMS quarters of the merged courses add, in merge order.
pub(super) fn terms(connection: &Connection) -> Result<Vec<String>, DataError> {
    let merged = select::<MergedTerm>(connection, IN_ORDER, [])?;
    Ok(merged.into_iter().map(|row| row.term).collect())
}

/// The visible catalog offerings `ids` name, by id.
pub(super) fn offerings_by_id<'a>(
    connection: &Connection,
    ids: impl IntoIterator<Item = &'a str>,
) -> Result<HashMap<String, Offering>, DataError> {
    let mut catalog = HashMap::new();
    for id in ids {
        let listed = "WHERE t.id=?1 AND t.missing_since IS NULL";
        if let Some(offering) = select::<Offering>(connection, listed, [id])?.pop() {
            catalog.insert(id.to_owned(), offering);
        }
    }
    Ok(catalog)
}
