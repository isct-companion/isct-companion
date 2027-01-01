//! LMS rows, one freshness key at a time. Each `apply_lms_*` runs in the
//! caller's transaction, writes its key's rows, marks what its inventory no
//! longer lists as missing and records the key fresh, so a key lands whole
//! or not at all.
use crate::store::{
    resolve_course_id,
    sync_state::{self, Commit},
    versioned::{put_read_row, records, Origin},
    DataError,
};
use app_rules::freshness::lms::StoredLmsCourse;
use app_rules::{
    error::{Coded, ErrorCode as C},
    freshness::{Dataset, Key, Outcome},
    school::lms::{
        id_of, lms_url, quarter_of, split_title, year_of, LmsAssignStates, LmsCourseContent,
        LmsDeadlines, LmsEnrolment, LmsHistoryMonth, StoredModule, Submission,
    },
    workspace::contracts::{self, Material},
    workspace::school_records::{LmsCourseRecord, LmsGridSlot, LmsSection},
};
use chrono::{DateTime, Datelike, Utc};
use rusqlite::{Connection, Row, Transaction};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};

#[derive(Debug, thiserror::Error)]
pub enum IngestError {
    #[error("{0}")]
    InvalidPayload(String),
    #[error("{0}")]
    Storage(String),
    /// The stored enrolment list does not hold this course (yet, or any
    /// more): its content waits for the list instead of failing.
    #[error("LMS course {0} is not enrolled")]
    NotEnrolled(u64),
}

impl From<String> for IngestError {
    fn from(message: String) -> Self {
        Self::InvalidPayload(message)
    }
}

impl From<&str> for IngestError {
    fn from(message: &str) -> Self {
        Self::InvalidPayload(message.to_string())
    }
}

impl From<DataError> for IngestError {
    fn from(error: DataError) -> Self {
        Self::Storage(error.to_string())
    }
}

impl From<rusqlite::Error> for IngestError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Storage(error.to_string())
    }
}

impl From<serde_json::Error> for IngestError {
    fn from(error: serde_json::Error) -> Self {
        Self::InvalidPayload(error.to_string())
    }
}

/// Marks the rows `sql` selects (ids of rows still present) that `live`
/// does not list as missing: the key's inventory no longer has them.
fn mark_missing(
    tx: &Transaction<'_>,
    table: &str,
    sql: &str,
    scope: impl rusqlite::Params,
    live: &HashSet<String>,
) -> Result<usize, IngestError> {
    let mut statement = tx.prepare(sql).map_err(IngestError::from)?;
    let old = statement
        .query_map(scope, |row| row.get::<_, String>(0))
        .map_err(IngestError::from)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(IngestError::from)?;
    drop(statement);
    let missing = app_infra::clock::now().to_rfc3339();
    crate::store::versioned::mark_missing_rows(tx, table, old, live, || missing.as_str())
        .map_err(IngestError::from)
}

/// Records `key` fresh in the transaction that wrote its rows.
fn commit_key(tx: &Transaction<'_>, key: Key, now: DateTime<Utc>) -> Result<(), IngestError> {
    sync_state::commit(
        tx,
        &key,
        Commit {
            validator: None,
            outcome: Outcome::Complete,
            message: None,
        },
        now,
    )?;
    Ok(())
}

/// The internal course id of an enrolled LMS course, from its stored row.
fn linked_course(tx: &Transaction<'_>, course: &LmsCourseRecord) -> Result<String, IngestError> {
    let year = course
        .year
        .unwrap_or_else(|| app_infra::clock::now().year());
    Ok(resolve_course_id(
        tx,
        "lms",
        &course.lms_id.to_string(),
        year,
        course.offering_id.as_deref(),
        Some(&course.shortname),
    )?)
}

/// The stored record of an enrolled (not missing) LMS course.
fn enrolled_course(
    tx: &Transaction<'_>,
    lms_course: u64,
) -> Result<Option<LmsCourseRecord>, IngestError> {
    let id = format!("lms-course:{lms_course}");
    Ok(records(tx, "WHERE t.id=?1 AND t.missing_since IS NULL", [id])?.pop())
}

/// One assignment row. Three keys share it, and each writes only what it
/// owns, merged with the stored row: `lms.course` its existence, title and
/// link; `lms.deadlines` (and `lms.history`) the due date and the open-work
/// hint; `lms.assign` submission, grade, `acceptsSubmission` and `takesFiles`.
#[derive(Clone, Debug)]
struct Assignment {
    cmid: u64,
    lms_course: u64,
    course: String,
    title: String,
    url: String,
    due_at: Option<String>,
    submission: Submission,
    grade: Option<String>,
    /// When an `lms.assign` read found this grade, for Today's new items;
    /// none for a grade the row's first read already had.
    graded_at: Option<String>,
    /// Whether an `lms.assign` read has given this row its state, which a
    /// later read compares grades against.
    state_read: bool,
    accepts_submission: Option<bool>,
    takes_files: Option<bool>,
}

impl Assignment {
    fn new(cmid: u64, lms_course: u64, course: String, title: &str, url: &str) -> Self {
        Self {
            cmid,
            lms_course,
            course,
            title: title.to_string(),
            url: url.to_string(),
            due_at: None,
            submission: Submission::Unknown,
            grade: None,
            graded_at: None,
            state_read: false,
            accepts_submission: None,
            takes_files: None,
        }
    }

    /// The present (not missing) row of `cmid`.
    fn load(tx: &Transaction<'_>, cmid: u64) -> Result<Option<Self>, IngestError> {
        let present = "WHERE t.lms_cmid=?1 AND t.missing_since IS NULL";
        let stored = records::<contracts::Assignment>(tx, present, [cmid])?.pop();
        Ok(stored.map(|row| Self {
            cmid,
            lms_course: row.lms_course_id.unwrap_or(0),
            course: row.course_id,
            title: row.title,
            url: row.source_url.unwrap_or_default(),
            due_at: row.due_at,
            submission: row.submission.unwrap_or(Submission::Unknown),
            grade: row.grade,
            graded_at: row.graded_at,
            state_read: row.state_read == Some(true),
            accepts_submission: row.accepts_submission,
            takes_files: row.takes_files,
        }))
    }

    fn due_timestamp(&self) -> Option<i64> {
        self.due_at
            .as_deref()
            .and_then(|due| DateTime::parse_from_rfc3339(due).ok())
            .map(|due| due.timestamp())
    }

    fn set_due(&mut self, timestamp: i64) {
        if let Some(due) = DateTime::from_timestamp(timestamp, 0) {
            self.due_at = Some(due.to_rfc3339());
        }
    }

    fn write(&self, tx: &Transaction<'_>) -> Result<bool, IngestError> {
        let cmid = self.cmid;
        let mut assignment = json!({"id":format!("lms-assignment:{cmid}"),"sourceKey":format!("lms:default:assignment:{cmid}"),"kind":"assignment","courseId":self.course,
            "lmsCmid":cmid,"lmsCourseId":self.lms_course,"title":self.title,"details":"","sourceUrl":self.url,
            "dueAt":self.due_at,"submission":self.submission});
        if let Some(grade) = &self.grade {
            assignment["grade"] = grade.clone().into();
        }
        if let Some(at) = &self.graded_at {
            assignment["gradedAt"] = at.clone().into();
        }
        if self.state_read {
            assignment["stateRead"] = true.into();
        }
        if let Some(accepts) = self.accepts_submission {
            assignment["acceptsSubmission"] = accepts.into();
        }
        if let Some(files) = self.takes_files {
            assignment["takesFiles"] = files.into();
        }
        Ok(put_read_row::<contracts::Assignment>(tx, assignment, Origin::Lms)?)
    }
}

/// Commits `lms.enrolment/all`: one row per enrolled course with its
/// weekly meetings by term, and every course the list no longer has marked
/// missing. Sections belong to `lms.course` and are kept.
pub fn apply_lms_enrolment(
    tx: &Transaction<'_>,
    enrolment: &LmsEnrolment,
    now: DateTime<Utc>,
) -> Result<usize, IngestError> {
    let mut changed = 0;
    let mut live = HashSet::new();
    for course in &enrolment.courses {
        let year = year_of(&course.shortname);
        let offering = (course.idnumber.len() == 9
            && course.idnumber.bytes().all(|b| b.is_ascii_digit()))
        .then(|| course.idnumber.clone());
        let lms_course_id = format!("lms-course:{}", course.id);
        live.insert(lms_course_id.clone());
        let stored: Option<LmsCourseRecord> = records(tx, "WHERE t.id=?1", [&lms_course_id])?.pop();
        let (mut timetables, sections) = stored
            .map(|stored| (stored.timetables, stored.sections))
            .unwrap_or_default();
        // Weekly meetings by term from the dashboard grids; terms this read
        // did not show keep what an earlier read saw.
        for grid in &enrolment.timetables {
            let shown = grid
                .meetings
                .get(&course.id)
                .cloned()
                .or_else(|| grid.unscheduled.contains(&course.id).then(Vec::new));
            if year.is_some_and(|year| grid.term.starts_with(&format!("{year}-"))) {
                let slots = shown.map(|slots| slots.into_iter().map(serde_json::from_value));
                let slots: Option<Vec<LmsGridSlot>> =
                    slots.map(Iterator::collect::<Result<_, _>>).transpose()?;
                timetables.insert(grid.term.clone(), slots);
            }
        }
        let value = json!({"id":lms_course_id,"sourceKey":format!("lms:default:course:{}",course.id),"lmsId":course.id,"offeringId":offering,
            "shortname":course.shortname,"title":split_title(&course.fullname,&enrolment.language),"year":year,
            "quarters":quarter_of(year,course.coursecategory),"url":course.viewurl,"hidden":course.hidden,
            "timetables":timetables,"sections":sections});
        changed += usize::from(put_read_row::<LmsCourseRecord>(tx, value, Origin::Lms)?);
        let lms_id = course.id.to_string();
        let academic_year = year.unwrap_or_else(|| app_infra::clock::now().year() as u32) as i32;
        resolve_course_id(
            tx,
            "lms",
            &lms_id,
            academic_year,
            offering.as_deref(),
            Some(&course.shortname),
        )?;
    }
    changed += mark_missing(
        tx,
        "lms_courses",
        "SELECT id FROM lms_courses WHERE missing_since IS NULL",
        [],
        &live,
    )?;
    commit_key(tx, Key::lms_enrolment(), now)?;
    Ok(changed)
}

/// Whether a read of a course read before shows `item` to the student for
/// the first time: a module LMS did not list before, or one it now shows.
/// LMS dates a changed file or a new post itself (`schedule::news_at`), so
/// only this news gets a stamp; any other rewrite of a row (a resolved link,
/// a moved section, a row that came back) is not news.
fn first_shown(previous: Option<&Material>, item: &Value) -> bool {
    item["visible"] == true && previous.is_none_or(|previous| previous.visible != Some(true))
}

/// Commits `lms.course/{id}`: the course's sections and every module as one
/// unit. Modules the outline no longer lists, and their assignment rows, are
/// marked missing in the same transaction.
pub fn apply_lms_course(
    tx: &Transaction<'_>,
    content: &LmsCourseContent,
    now: DateTime<Utc>,
) -> Result<usize, IngestError> {
    let course_id = content.course_id;
    let mut course = enrolled_course(tx, course_id)?.ok_or(IngestError::NotEnrolled(course_id))?;
    let linked = linked_course(tx, &course)?;
    let read_before = sync_state::get(tx, &Key::new(Dataset::LmsCourse, course_id.to_string()))?
        .is_some_and(|state| state.fetched_at.is_some());
    let mut changed = 0;

    // Sections: the new outline; a section read without a body keeps its
    // stored one.
    let mut sections: Vec<LmsSection> =
        serde_json::from_value(Value::Array(content.sections.clone()))?;
    for section in sections.iter_mut().filter(|s| s.body_html.is_none()) {
        let prior = course.sections.iter().find(|old| old.id == section.id);
        section.body_html = prior.and_then(|old| old.body_html.clone());
    }
    course.sections = sections.clone();
    let row = serde_json::to_value(&course)?;
    changed += usize::from(put_read_row::<LmsCourseRecord>(tx, row, Origin::Lms)?);

    let section_of: HashMap<u64, (&str, i64)> = sections
        .iter()
        .filter_map(|s| Some((s.id?, (s.title.as_deref().unwrap_or(""), s.number.unwrap_or(0)))))
        .collect();
    let mut live = HashSet::new();
    let mut live_assignments = HashSet::new();
    let mut new_assignment = false;
    for cm in &content.modules {
        let Some(cmid) = id_of(cm.get("id")) else {
            continue;
        };
        let module = cm.get("module").and_then(Value::as_str).unwrap_or("");
        let url = cm.get("url").and_then(Value::as_str).unwrap_or("");
        if !url.is_empty() && !lms_url(url) {
            return Err("LMS item URL failed validation".into());
        }
        let section = id_of(cm.get("sectionid"))
            .and_then(|id| section_of.get(&id).copied())
            .unwrap_or(("", 0));
        let item_id = format!("lms-item:{cmid}");
        live.insert(item_id.clone());
        let name = cm.get("name").and_then(Value::as_str).unwrap_or("");
        let previous = records::<Material>(tx, "WHERE t.id=?1", [&item_id])?.pop();
        let stored = previous.as_ref();
        // What a read leaves out, a stored row keeps. A folder's files come
        // from opening it, not from the crawl.
        let body = cm
            .get("bodyHtml")
            .cloned()
            .or_else(|| Some(stored?.body_html.clone()?.into()));
        let resource_url = cm
            .get("resourceUrl")
            .cloned()
            .or_else(|| Some(stored?.resource_url.clone()?.into()));
        let posts = match cm.get("forumPosts") {
            Some(posts) => Some(posts.clone()),
            None => stored
                .and_then(|row| row.forum_posts.as_ref())
                .map(serde_json::to_value)
                .transpose()?,
        };
        let folder_files = stored.and_then(|row| row.folder_files.as_ref());
        let mut item = json!({"id":item_id,"sourceKey":format!("lms:default:material:{cmid}"),"kind":"material","courseId":linked,"cmid":cmid,"lmsCourseId":course_id,"sectionNumber":section.1,
            "sectionId":id_of(cm.get("sectionid")),"bodyHtml":body,"resourceUrl":resource_url,"folderFiles":folder_files,"sectionTitle":section.0,"module":module,"name":name,
            "session":section.1,"title":name,"type":"link","url":url,"modified":cm.get("modified"),
            "visible":cm.get("visible").and_then(Value::as_bool).unwrap_or(false) && cm.get("uservisible").and_then(Value::as_bool).unwrap_or(false)});
        if let Some(posts) = posts {
            item["forumPosts"] = posts;
        }
        // Only a row with news carries the stamp, so the others keep their hash.
        if read_before && first_shown(stored, &item) {
            item["newAt"] = now.to_rfc3339().into();
        } else if let Some(at) = stored.and_then(|row| row.new_at.as_deref()) {
            item["newAt"] = at.into();
        }
        changed += usize::from(put_read_row::<Material>(tx, item, Origin::Lms)?);
        if matches!(module, "assign" | "quiz") {
            let row = match Assignment::load(tx, cmid)? {
                Some(mut row) => {
                    row.lms_course = course_id;
                    row.course = linked.clone();
                    row.title = name.to_string();
                    row.url = url.to_string();
                    row
                }
                None => {
                    new_assignment = true;
                    Assignment::new(cmid, course_id, linked.clone(), name, url)
                }
            };
            changed += usize::from(row.write(tx)?);
            live_assignments.insert(format!("lms-assignment:{cmid}"));
        }
    }
    changed += mark_missing(
        tx,
        "lms_items",
        "SELECT id FROM lms_items WHERE lms_course_id=?1 AND missing_since IS NULL",
        [course_id],
        &live,
    )?;
    changed += mark_missing(
        tx,
        "assignments",
        "SELECT id FROM assignments WHERE lms_course_id=?1 AND missing_since IS NULL",
        [course_id],
        &live_assignments,
    )?;
    // A new assignment has no state yet: the course's `lms.assign` key no
    // longer covers it, so it reads as missing and is read next.
    if new_assignment {
        sync_state::invalidate(tx, &Key::lms_assignments(course_id))?;
    }
    commit_key(tx, Key::new(Dataset::LmsCourse, course_id.to_string()), now)?;
    Ok(changed)
}

/// Whether `lms.assign/{lms_course}` is stored, so it owns the course's
/// submission states. Cached per apply.
fn assign_owns(
    tx: &Transaction<'_>,
    lms_course: u64,
    cache: &mut HashMap<u64, bool>,
) -> Result<bool, IngestError> {
    if let Some(known) = cache.get(&lms_course) {
        return Ok(*known);
    }
    let known = sync_state::get(tx, &Key::lms_assignments(lms_course))?
        .is_some_and(|state| state.fetched_at.is_some());
    cache.insert(lms_course, known);
    Ok(known)
}

/// Commits `lms.deadlines/all`: due dates of open and upcoming work, and
/// the open-work hint. A course whose `lms.assign` key is stored owns its
/// submission states; for it the hint only moves open work that left the
/// list before its deadline to submitted. Open work of an enrolled course
/// whose outline has not been read yet gets its row here.
pub fn apply_lms_deadlines(
    tx: &Transaction<'_>,
    deadlines: &LmsDeadlines,
    now: DateTime<Utc>,
) -> Result<usize, IngestError> {
    let mut changed = 0;
    // Due dates: the calendar's due event, else the open-work event's time.
    let dated: HashMap<u64, i64> = deadlines
        .dated_events
        .iter()
        .filter(|v| matches!(v.get("eventtype").and_then(Value::as_str), Some("due" | "close")))
        .filter_map(|v| Some((id_of(v.get("instance"))?, v.get("timesort")?.as_i64()?)))
        .collect();
    let mut listed: HashMap<u64, &Value> = HashMap::new();
    for event in &deadlines.action_events {
        let module = event
            .get("modulename")
            .and_then(Value::as_str)
            .unwrap_or("");
        let url = event.get("url").and_then(Value::as_str).unwrap_or("");
        if !matches!(module, "assign" | "quiz") || (!url.is_empty() && !lms_url(url)) {
            continue;
        }
        if let Some(cmid) = id_of(event.get("instance")) {
            listed.insert(cmid, event);
        }
    }
    let due_of = |cmid: u64| {
        dated.get(&cmid).copied().or_else(|| {
            listed
                .get(&cmid)
                .and_then(|event| event.get("timesort"))
                .and_then(Value::as_i64)
        })
    };
    let mut assign_owned: HashMap<u64, bool> = HashMap::new();
    // Rows this read says something about, and every row still open.
    let mut cmids: HashSet<u64> = listed.keys().chain(dated.keys()).copied().collect();
    let mut statement = tx
        .prepare("SELECT lms_cmid FROM assignments WHERE submission='open' AND missing_since IS NULL AND lms_cmid IS NOT NULL")
        .map_err(IngestError::from)?;
    let open = statement
        .query_map([], |row| row.get::<_, i64>(0))
        .map_err(IngestError::from)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(IngestError::from)?;
    drop(statement);
    cmids.extend(open.into_iter().map(|cmid| cmid as u64));

    let mut cmids: Vec<u64> = cmids.into_iter().collect();
    cmids.sort_unstable();
    // Courses that got an assignment row here, before its state was read.
    let mut stateless = BTreeSet::new();
    for cmid in cmids {
        let event = listed.get(&cmid).copied();
        let mut row = match Assignment::load(tx, cmid)? {
            Some(row) => row,
            None => {
                let Some(event) = event else {
                    continue;
                };
                let Some(lms_course) =
                    id_of(event.get("course").and_then(|course| course.get("id")))
                else {
                    continue;
                };
                let Some(course) = enrolled_course(tx, lms_course)? else {
                    continue;
                };
                let title = event
                    .get("activityname")
                    .or_else(|| event.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let url = event.get("url").and_then(Value::as_str).unwrap_or("");
                stateless.insert(lms_course);
                Assignment::new(cmid, lms_course, linked_course(tx, &course)?, title, url)
            }
        };
        if let Some(due) = due_of(cmid) {
            row.set_due(due);
        }
        let owned = assign_owns(tx, row.lms_course, &mut assign_owned)?;
        if event.is_some() {
            if !owned {
                row.submission = Submission::Open;
            }
        } else if row.submission == Submission::Open {
            if row.due_timestamp().is_some_and(|due| due > now.timestamp()) {
                row.submission = Submission::Submitted;
            } else if !owned {
                // Open work that left the list after its deadline: unknown.
                row.submission = Submission::Unknown;
            }
        }
        if row.write(tx)? {
            changed += 1;
            // The course's own assignment states may tell more now: its read
            // falls due (`d/azfvr2`). A read started before this commit does
            // not answer the mark.
            sync_state::mark_due(tx, &Key::lms_assignments(row.lms_course), now)?;
        }
    }
    for lms_course in stateless {
        sync_state::invalidate(tx, &Key::lms_assignments(lms_course))?;
    }
    commit_key(tx, Key::lms_deadlines(), now)?;
    Ok(changed)
}

/// Commits `lms.assign/{id}`: one's own state of each assignment and quiz
/// the course's outline has a row for. Due dates, titles and links stay.
pub fn apply_lms_assign(
    tx: &Transaction<'_>,
    states: &LmsAssignStates,
    now: DateTime<Utc>,
) -> Result<usize, IngestError> {
    let mut changed = 0;
    let mut cmids: Vec<&u64> = states.states.keys().collect();
    cmids.sort_unstable();
    for cmid in cmids {
        let Some(mut row) = Assignment::load(tx, *cmid)? else {
            continue;
        };
        if row.lms_course != states.course_id {
            continue;
        }
        let state = &states.states[cmid];
        if state.grade.is_none() {
            row.graded_at = None;
        } else if row.state_read && row.grade != state.grade {
            row.graded_at = Some(now.to_rfc3339());
        }
        row.state_read = true;
        row.submission = state.submission;
        row.grade = state.grade.clone();
        row.accepts_submission = state.accepts_submission;
        // A read without the settings keeps what they last said.
        row.takes_files = state.takes_files.or(row.takes_files);
        changed += usize::from(row.write(tx)?);
    }
    commit_key(tx, Key::lms_assignments(states.course_id), now)?;
    Ok(changed)
}

/// Commits `lms.history/{YYYY-MM}`: the month's due dates for assignments
/// that have no due date or one that has passed. A future due date belongs
/// to `lms.deadlines`.
pub fn apply_lms_history(
    tx: &Transaction<'_>,
    month: &LmsHistoryMonth,
    now: DateTime<Utc>,
) -> Result<usize, IngestError> {
    let mut changed = 0;
    for event in &month.events {
        if !matches!(event.get("eventtype").and_then(Value::as_str), Some("due" | "close")) {
            continue;
        }
        let (Some(cmid), Some(due)) =
            (id_of(event.get("instance")), event.get("timesort").and_then(Value::as_i64))
        else {
            continue;
        };
        let Some(mut row) = Assignment::load(tx, cmid)? else {
            continue;
        };
        if row
            .due_timestamp()
            .is_some_and(|stored| stored > now.timestamp())
        {
            continue;
        }
        row.set_due(due);
        changed += usize::from(row.write(tx)?);
    }
    commit_key(tx, Key::new(Dataset::LmsHistory, month.month.clone()), now)?;
    Ok(changed)
}

/// What the store holds of a course's modules, for [`StoredModule`].
pub fn stored_modules(
    connection: &Connection,
    lms_course: u64,
) -> Result<HashMap<u64, StoredModule>, IngestError> {
    // A cached introduction alone does not include a forum's posts.
    let mut statement = connection.prepare(
        "SELECT cmid, modified,
                CASE module WHEN 'forum' THEN forum_posts ELSE body_html END IS NOT NULL
         FROM lms_items
         WHERE lms_course_id=?1 AND missing_since IS NULL AND cmid IS NOT NULL",
    )?;
    let modules = statement
        .query_map([lms_course], |row| {
            let module = StoredModule {
                modified: row.get(1)?,
                has_body: row.get(2)?,
            };
            Ok((row.get(0)?, module))
        })?
        .collect::<Result<_, _>>()?;
    Ok(modules)
}

/// Every enrolled (not missing) LMS course.
pub fn stored_courses(connection: &Connection) -> Result<Vec<StoredLmsCourse>, IngestError> {
    // Without the sections, whose texts are most of a course.
    let mut statement = connection.prepare_cached(
        "SELECT lms_id, title, shortname, year, quarters, timetables FROM lms_courses
         WHERE missing_since IS NULL ORDER BY id",
    )?;
    let mut rows = statement.query([])?;
    let mut courses = Vec::new();
    while let Some(row) = rows.next()? {
        fn json<T: DeserializeOwned>(row: &Row<'_>, column: usize) -> Result<T, IngestError> {
            Ok(serde_json::from_str(&row.get::<_, String>(column)?)?)
        }
        let title = json(row, 1)?;
        let shortname: String = row.get(2)?;
        let names = (&title, shortname.as_str());
        let (quarters, timetables): (Vec<String>, _) = (json(row, 4)?, json(row, 5)?);
        courses.push(StoredLmsCourse::new(row.get(0)?, names, row.get(3)?, &quarters, &timetables));
    }
    Ok(courses)
}

impl Coded for IngestError {
    fn code(&self) -> C {
        match self {
            IngestError::InvalidPayload(_) => C::SchoolSiteChanged,
            IngestError::Storage(_) => C::Storage,
            IngestError::NotEnrolled(_) => C::LmsNotEnrolled,
        }
    }
}
