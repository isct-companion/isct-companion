use super::{
    feeds::object_mut, AcademicCalendar, ClassSchedules, CourseManifest, Departments,
    ImportantDates, PublishedExamFeed, SubjectRegistry, SubscriptionError,
};
use crate::store::{
    offering_course_id,
    versioned::{content_hash, put_read_row, Origin, ReadRecord},
};
use app_rules::workspace::contracts::{
    AcademicCalendarDay, ClassSchedule, Department, Exam, ImportantDate, RecommendedCourse,
};
use rusqlite::Transaction;
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

pub fn apply_reference(
    tx: &Transaction<'_>,
    selected_calendar: Option<&AcademicCalendar>,
    selected_departments: Option<&Departments>,
) -> Result<usize, SubscriptionError> {
    let empty_calendar = AcademicCalendar {
        schema_version: 1,
        academic_year: 0,
        source: vec![],
        quarters: BTreeMap::new(),
        days: vec![],
        teaching_ranges: BTreeMap::new(),
        exam_ranges: BTreeMap::new(),
    };
    let empty_departments = Departments {
        schema_version: 1,
        admission_year: 0,
        source: vec![],
        departments: vec![],
    };
    let calendar = selected_calendar.unwrap_or(&empty_calendar);
    let departments = selected_departments.unwrap_or(&empty_departments);
    let calendar_value = serde_json::to_value(calendar).map_err(SubscriptionError::from)?;
    let departments_value = serde_json::to_value(departments).map_err(SubscriptionError::from)?;
    let calendar_hash = content_hash(&calendar_value)?;
    let guide_hash = content_hash(&departments_value)?;
    let (from_calendar, from_guide) =
        (Origin::Reference(&calendar_hash), Origin::Reference(&guide_hash));
    let mut changed = 0;
    let mut calendar_ids = HashSet::new();
    for (quarter, range) in &calendar.quarters {
        for (kind, date) in [("quarter-start", &range.start), ("quarter-end", &range.end)] {
            let id = format!("calendar:{}:{kind}:{quarter}", calendar.academic_year);
            calendar_ids.insert(id.clone());
            let label = json!({"ja":format!("{quarter} {}",if kind=="quarter-start"{"開始"}else{"終了"}),"en":format!("{quarter} {}",if kind=="quarter-start"{"starts"}else{"ends"})});
            let mut value = json!({"id":id,"academicYear":calendar.academic_year,"date":date,"type":kind,"quarter":quarter,"label":label,"provenance":{"source":calendar.source}});
            if kind == "quarter-start" {
                if let Some(ranges) = calendar.teaching_ranges.get(quarter) {
                    value["teachingRanges"] = json!(ranges);
                }
                if let Some(ranges) = calendar.exam_ranges.get(quarter) {
                    value["examRanges"] = json!(ranges);
                }
            }
            changed += usize::from(put_read_row::<AcademicCalendarDay>(tx, value, from_calendar)?);
        }
    }
    for day in &calendar.days {
        let id = format!("calendar:{}:day:{}", calendar.academic_year, day.date);
        calendar_ids.insert(id.clone());
        let mut value = serde_json::to_value(day).map_err(SubscriptionError::from)?;
        let object = object_mut(&mut value, "calendar day")?;
        object.insert("id".into(), id.into());
        object.insert("academicYear".into(), calendar.academic_year.into());
        object.insert("provenance".into(), json!({"source":calendar.source}));
        changed += usize::from(put_read_row::<AcademicCalendarDay>(tx, value, from_calendar)?);
    }
    let mut department_ids = HashSet::new();
    let mut recommended_ids = HashSet::new();
    for department in &departments.departments {
        let id = format!("cohort:{}:department:{}", departments.admission_year, department.id);
        department_ids.insert(id.clone());
        let mut value = serde_json::to_value(department).map_err(SubscriptionError::from)?;
        let object = object_mut(&mut value, "department")?;
        object.insert("id".into(), id.into());
        object.insert("admissionYear".into(), departments.admission_year.into());
        object.insert("cohortYear".into(), departments.admission_year.into());
        object.insert("provenance".into(), json!({"source":departments.source}));
        changed += usize::from(put_read_row::<Department>(tx, value, from_guide)?);
        for course in &department.recommended {
            let id = format!(
                "cohort:{}:recommended:{}:{}:{}",
                departments.admission_year, department.id, course.code, course.group
            );
            recommended_ids.insert(id.clone());
            let mut value = serde_json::to_value(course).map_err(SubscriptionError::from)?;
            let object = object_mut(&mut value, "recommended course")?;
            object.insert("id".into(), id.into());
            object.insert("admissionYear".into(), departments.admission_year.into());
            object.insert("cohortYear".into(), departments.admission_year.into());
            object.insert("departmentId".into(), department.id.clone().into());
            object.insert(
                "departmentRowId".into(),
                format!("cohort:{}:department:{}", departments.admission_year, department.id)
                    .into(),
            );
            object.insert(
                "provenance".into(),
                json!({"source":departments.source,"guidePdf":department.guide_pdf}),
            );
            changed += usize::from(put_read_row::<RecommendedCourse>(tx, value, from_guide)?);
        }
    }
    for (table, prefix, live) in [
        (
            "academic_calendar",
            format!("calendar:{}:%", calendar.academic_year),
            calendar_ids,
        ),
        (
            "departments",
            format!("cohort:{}:department:%", departments.admission_year),
            department_ids,
        ),
        (
            "recommended_courses",
            format!("cohort:{}:recommended:%", departments.admission_year),
            recommended_ids,
        ),
    ] {
        if (table == "academic_calendar" && selected_calendar.is_none())
            || (table != "academic_calendar" && selected_departments.is_none())
        {
            continue;
        }
        changed += mark_missing(tx, table, &prefix, &live)?;
    }
    Ok(changed)
}

fn mark_missing(
    tx: &Transaction<'_>,
    table: &str,
    prefix: &str,
    live: &HashSet<String>,
) -> Result<usize, SubscriptionError> {
    let mut statement = tx
        .prepare(&format!("SELECT id FROM {table} WHERE id LIKE ?1 AND missing_since IS NULL"))
        .map_err(SubscriptionError::from)?;
    let old = statement
        .query_map([prefix], |row| row.get::<_, String>(0))
        .map_err(SubscriptionError::from)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(SubscriptionError::from)?;
    drop(statement);
    crate::store::versioned::mark_missing_rows(tx, table, old, live, || {
        app_infra::clock::now().to_rfc3339()
    })
    .map_err(SubscriptionError::from)
}

/// Where a published feed's entries are kept: one row each, named
/// `row:<entry>` and known to the school's side as `source_key:<entry>`.
struct FeedRows {
    row: String,
    source_key: String,
    academic_year: i32,
    provenance: Value,
}

/// Writes a feed's entries as rows of `R` and marks the rows it no longer lists
/// missing. `extend` adds what one kind of entry keeps besides its own fields.
fn apply_feed<R: ReadRecord, T: Serialize>(
    tx: &Transaction<'_>,
    feed: &impl Serialize,
    rows: &FeedRows,
    entries: &[T],
    extend: impl Fn(&T, &mut Map<String, Value>) -> Result<(), SubscriptionError>,
) -> Result<usize, SubscriptionError> {
    let source_hash = content_hash(&serde_json::to_value(feed)?)?;
    let mut changed = 0;
    let mut live = HashSet::new();
    for entry in entries {
        let mut value = serde_json::to_value(entry)?;
        let object = object_mut(&mut value, R::TABLE)?;
        let entry_id = object
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| SubscriptionError::from("a feed entry has no id"))?;
        let id = format!("{}:{entry_id}", rows.row);
        let source_key = format!("{}:{entry_id}", rows.source_key);
        object.insert("id".into(), id.clone().into());
        object.insert("academicYear".into(), rows.academic_year.into());
        extend(entry, object)?;
        object.insert("sourceKey".into(), source_key.into());
        object.insert("provenance".into(), rows.provenance.clone());
        changed += usize::from(put_read_row::<R>(tx, value, Origin::Reference(&source_hash))?);
        live.insert(id);
    }
    changed += mark_missing(tx, R::TABLE, &format!("{}:%", rows.row), &live)?;
    Ok(changed)
}

pub fn apply_important_dates(
    tx: &Transaction<'_>,
    feed: &ImportantDates,
) -> Result<usize, SubscriptionError> {
    let rows = FeedRows {
        row: format!("important-date:{}", feed.academic_year),
        source_key: format!("reference:important-dates:{}", feed.academic_year),
        academic_year: feed.academic_year,
        provenance: json!({"source":feed.source}),
    };
    apply_feed::<ImportantDate, _>(tx, feed, &rows, &feed.entries, |_, _| Ok(()))
}

pub fn apply_class_schedules(
    tx: &Transaction<'_>,
    feed: &ClassSchedules,
) -> Result<usize, SubscriptionError> {
    let rows = FeedRows {
        row: format!("class-schedule:{}", feed.academic_year),
        source_key: format!("reference:class-schedules:{}", feed.academic_year),
        academic_year: feed.academic_year,
        provenance: json!({"source":feed.source}),
    };
    apply_feed::<ClassSchedule, _>(tx, feed, &rows, &feed.entries, |_, _| Ok(()))
}

pub fn apply_exam_feed(
    tx: &Transaction<'_>,
    published: &PublishedExamFeed,
) -> Result<usize, SubscriptionError> {
    let academic_year = published.feed.academic_year;
    let of = format!("{academic_year}:{}:{}", published.level, published.quarter);
    let rows = FeedRows {
        row: format!("{}:{of}", published.kind.row_prefix()),
        source_key: format!("{}:{of}", published.kind.source_key_prefix()),
        academic_year,
        provenance: json!({"source":published.feed.source,"dataUrl":published.url}),
    };
    let entries = &published.feed.entries;
    apply_feed::<Exam, _>(tx, &published.feed, &rows, entries, |entry, object| {
        object.insert("level".into(), published.level.clone().into());
        if let Some(offering_id) = entry.syllabus_course_id.as_deref() {
            let course_id = offering_course_id(tx, academic_year, offering_id)?;
            object.insert("courseId".into(), course_id.into());
        }
        Ok(())
    })
}

/// Replaces the subject registry: each subject and its merge, and which
/// subject each code belongs to. Returns the subjects written.
pub fn apply_subjects(
    tx: &Transaction<'_>,
    registry: &SubjectRegistry,
) -> Result<usize, SubscriptionError> {
    tx.execute_batch("DELETE FROM subject_codes; DELETE FROM subjects;")
        .map_err(SubscriptionError::from)?;
    let mut subject = tx
        .prepare("INSERT INTO subjects (id, merged_into) VALUES (?1, ?2)")
        .map_err(SubscriptionError::from)?;
    let mut code = tx
        .prepare("INSERT INTO subject_codes (code, subject_id) VALUES (?1, ?2)")
        .map_err(SubscriptionError::from)?;
    for entry in &registry.subjects {
        subject
            .execute(rusqlite::params![entry.id, entry.merged_into])
            .map_err(SubscriptionError::from)?;
        for printed in &entry.codes {
            code.execute(rusqlite::params![printed, entry.id])
                .map_err(SubscriptionError::from)?;
        }
    }
    crate::store::settle_courses(tx)?;
    Ok(registry.subjects.len())
}

/// Writes one year's course catalog: the offerings of every downloaded
/// file, missing marks on the year's offerings no file lists any more, and
/// the hash and size of each file, so the next read downloads only files
/// that changed.
pub fn apply_courses(
    tx: &Transaction<'_>,
    manifest: &CourseManifest,
) -> Result<usize, SubscriptionError> {
    let year = manifest.academic_year;
    let unchanged_groups = manifest
        .files
        .iter()
        .filter(|listed| listed.file.is_none())
        .map(|listed| {
            super::courses::course_path_group(&listed.source)
                .ok_or_else(|| SubscriptionError::from("invalid course path in manifest"))
        })
        .collect::<Result<HashSet<_>, _>>()?;
    // Only retire rows from files the manifest replaced or dropped.
    let mut statement = tx
        .prepare(
            "SELECT id, json_extract(value,'$.catalogFile') FROM offerings
             WHERE year=?1 AND missing_since IS NULL AND deleted_at IS NULL",
        )
        .map_err(SubscriptionError::from)?;
    let stored = statement
        .query_map([year], |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)))
        .map_err(SubscriptionError::from)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(SubscriptionError::from)?;
    drop(statement);
    let candidates = stored
        .into_iter()
        .filter_map(|(id, group)| {
            (!group.is_some_and(|group| unchanged_groups.contains(group.as_str()))).then_some(id)
        })
        .collect();
    let before = if unchanged_groups.len() < manifest.files.len() {
        crate::store::own_offerings(tx)?
    } else {
        HashMap::new()
    };
    let files = || {
        manifest
            .files
            .iter()
            .filter_map(|listed| listed.file.as_ref())
    };
    let rows = files().flat_map(|file| {
        file.offerings
            .iter()
            .map(|offering| offering.row(year, &file.group.id))
    });
    let mut changed = crate::store::DataStore::catalog_upsert_offerings_in(tx, rows)?;
    let live = files()
        .flat_map(|file| file.offerings.iter().map(|offering| offering.id.clone()))
        .collect();
    changed +=
        crate::store::versioned::mark_missing_rows(tx, "offerings", candidates, &live, || {
            app_infra::clock::now().to_rfc3339()
        })
        .map_err(SubscriptionError::from)?;
    crate::store::record_changes(tx, &before)?;
    tx.execute("DELETE FROM catalog_files WHERE year=?1", [year])
        .map_err(SubscriptionError::from)?;
    for listed in &manifest.files {
        let rows = listed
            .file
            .as_ref()
            .map_or(listed.stored_rows, |file| file.offerings.len());
        tx.execute(
            "INSERT INTO catalog_files (year, source, hash, rows) VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![year, listed.source, listed.hash, rows as i64],
        )
        .map_err(SubscriptionError::from)?;
    }
    // Codes the new catalog lists may name the subject of a temporary course.
    crate::store::settle_courses(tx)?;
    Ok(changed)
}
