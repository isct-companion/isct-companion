use crate::{
    ingest::lms::IngestError,
    store::{
        resolve_course_id,
        sync_state::{self, Commit},
        versioned::{content_hash, put_read_row, records, Origin},
    },
};
use app_rules::school::kyomu::{registration_scope, RegistrationScope};
use app_rules::{
    freshness::{Dataset, Key, Outcome},
    school::kyomu::{
        declared_credits, gpa_summaries, requirements, supported_kyomu_kind, KyomuPayload,
    },
    workspace::contracts::GpaSummary,
    workspace::school_records::{
        GpaByTerm, Grade, Registration, RegistrationState, RequirementProgress,
    },
};
use rusqlite::{params, Transaction};
use serde_json::{json, Value};
use std::collections::HashSet;

fn mark_missing(
    tx: &Transaction<'_>,
    table: &str,
    prefix: &str,
    live: &HashSet<String>,
) -> Result<usize, IngestError> {
    let mut statement = tx
        .prepare(&format!("SELECT id FROM {table} WHERE id LIKE ?1 AND missing_since IS NULL"))
        .map_err(IngestError::from)?;
    let pattern = format!("{prefix}%");
    let stale = statement
        .query_map([pattern], |row| row.get::<_, String>(0))
        .map_err(IngestError::from)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(IngestError::from)?;
    drop(statement);
    let missing = app_infra::clock::now().to_rfc3339();
    crate::store::versioned::mark_missing_rows(tx, table, stale, live, || missing.as_str())
        .map_err(IngestError::from)
}

fn grade_row_id(
    graduate_flat: bool,
    section: &str,
    row: &Value,
    index: usize,
) -> Result<String, IngestError> {
    let code = row.get("code").and_then(Value::as_str).unwrap_or("");
    let completed = row.get("completed").and_then(Value::as_str).unwrap_or("");
    if !graduate_flat {
        return Ok(format!("kyomu-grade:{code}:{completed}:{index}"));
    }
    let normalized = |value: &str| value.split_whitespace().collect::<Vec<_>>().join(" ");
    let section = normalized(section);
    let title = normalized(row.get("title").and_then(Value::as_str).unwrap_or(""));
    let completed = normalized(completed);
    if section.is_empty() || title.is_empty() || completed.is_empty() {
        return Err("graduate grade identity is incomplete".into());
    }
    let identity = content_hash(&json!({
        "section": section,
        "title": title,
        "completed": completed,
    }))?;
    Ok(format!("kyomu-grade:flat:{identity}"))
}

/// Stores one approved 教務 page; a registered list expires rows inside the
/// scope it proves. A declared page stored this way only adds: use
/// [`apply_kyomu_in_scope`] with the scope of the registered list read
/// beside it to let it drop courses.
pub fn apply_kyomu_payload(
    tx: &Transaction<'_>,
    payload: &KyomuPayload,
) -> Result<usize, IngestError> {
    apply_page(tx, payload, registration_scope(payload).as_ref())
}

/// Stores a page with the registered list's scope already proven
/// ([`registration_scope`]): a registered list's own, or for a declared
/// page that of the list read in the same operation, inside which courses
/// it no longer lists leave.
pub fn apply_kyomu_in_scope(
    tx: &Transaction<'_>,
    payload: &KyomuPayload,
    scope: &RegistrationScope,
) -> Result<usize, IngestError> {
    apply_page(tx, payload, Some(scope))
}

/// `scope`: what the registered list of this operation covers, the only
/// ground for expiring registered or declared rows.
fn apply_page(
    tx: &Transaction<'_>,
    payload: &KyomuPayload,
    scope: Option<&RegistrationScope>,
) -> Result<usize, IngestError> {
    if payload.status != "ok" {
        return Err("教務 extraction is not ready".into());
    }
    let mut changed = 0;
    match payload.kind.as_str() {
        "profile" => {
            let academic = json!({"department":payload.data["department"],"admittedOn":payload.data["admittedOn"],"programme":payload.data["programme"],"entryCategory":payload.data["entryCategory"]});
            let value = serde_json::to_string(&academic)?;
            let hash = content_hash(&academic)?;
            changed += tx.execute("INSERT INTO school_identity(key,value,hash,updated_at,updated_by,rev,source)
                VALUES('kyomuAcademicIdentity',?1,?2,?3,'kyomu',1,'kyomu') ON CONFLICT(key) DO UPDATE SET
                value=excluded.value,hash=excluded.hash,updated_at=excluded.updated_at,rev=school_identity.rev+1
                WHERE school_identity.hash<>excluded.hash", params![value,hash,app_infra::clock::now().to_rfc3339()])?;
        }
        "registrations" => {
            let mut state_ids = HashSet::new();
            if let Some(state) = payload.data.get("state") {
                let id = "kyomu-registration-state";
                state_ids.insert(id.to_string());
                let mut value = state.clone();
                if let Some(o) = value.as_object_mut() {
                    o.insert("id".into(), id.into());
                }
                changed +=
                    usize::from(put_read_row::<RegistrationState>(tx, value, Origin::Kyomu)?);
            }
            let mut ids = HashSet::new();
            for course in payload
                .data
                .get("courses")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let Some(offering) = course.get("offeringId").and_then(Value::as_str) else {
                    continue;
                };
                if let Some(Ok(year)) = offering.get(..4).map(str::parse::<i32>) {
                    let code = course.get("code").and_then(Value::as_str);
                    resolve_course_id(tx, "kyomu", offering, year, Some(offering), code)?;
                }
                let id = format!("kyomu-registration:{offering}");
                ids.insert(id.clone());
                let mut value = course.clone();
                if let Some(o) = value.as_object_mut() {
                    o.insert("id".into(), id.into());
                }
                changed += usize::from(put_read_row::<Registration>(tx, value, Origin::Kyomu)?);
            }
            // This page covers one academic year. Never expire previous years.
            if let Some(scope) = scope {
                changed += expire_registration_scope(
                    tx,
                    "kyomu-registration:",
                    scope.year,
                    &scope.quarters,
                    &ids,
                )?;
            }
            changed +=
                mark_missing(tx, "registration_states", "kyomu-registration-state", &state_ids)?;
        }
        "declared" => {
            let rows = declared_credits(&payload.data);
            let live: HashSet<String> = rows
                .iter()
                .filter_map(|row| row["id"].as_str().map(str::to_string))
                .collect();
            for row in rows {
                changed += usize::from(put_read_row::<Registration>(tx, row, Origin::Kyomu)?);
            }
            // Rows leave the declared list only inside the scope the
            // registered list read in this operation covers, and only when
            // every listed row is of that year (`d/h8nbng`).
            if let Some(scope) =
                scope.filter(|scope| rows_of_year(&live, "kyomu-declared:", scope.year))
            {
                changed += expire_registration_scope(
                    tx,
                    "kyomu-declared:",
                    scope.year,
                    &scope.quarters,
                    &live,
                )?;
            }
        }
        "grades" => {
            let mut live = HashSet::new();
            let graduate_flat =
                payload.data.get("shape").and_then(Value::as_str) == Some("graduate-flat");
            for group in payload
                .data
                .get("groups")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let category = group.get("category").and_then(Value::as_str).unwrap_or("");
                let section = group.get("section").and_then(Value::as_str).unwrap_or("");
                for (index, row) in group
                    .get("rows")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .enumerate()
                {
                    let id = grade_row_id(graduate_flat, section, row, index)?;
                    if !live.insert(id.clone()) {
                        return Err("duplicate graduate grade identity".into());
                    }
                    let mut value = row.clone();
                    if let Some(o) = value.as_object_mut() {
                        o.insert("id".into(), id.clone().into());
                        o.insert("category".into(), json!({"ja":category}));
                    }
                    changed += usize::from(put_read_row::<Grade>(tx, value, Origin::Kyomu)?);
                }
            }
            changed += mark_missing(tx, "grades", "kyomu-grade:", &live)?;
        }
        "requirements" => {
            let mut live = HashSet::new();
            for (id, record) in requirements(&payload.data) {
                live.insert(id);
                changed +=
                    usize::from(put_read_row::<RequirementProgress>(tx, record, Origin::Kyomu)?);
            }
            changed += mark_missing(tx, "requirement_progress", "kyomu-requirement:", &live)?;
        }
        "gpa" => {
            let mut summary_ids = HashSet::new();
            for summary in gpa_summaries(&payload.data, app_infra::clock::now()) {
                summary_ids.insert(summary["id"].as_str().unwrap_or_default().to_string());
                changed += usize::from(put_read_row::<GpaSummary>(tx, summary, Origin::Kyomu)?);
            }
            let mut term_ids = HashSet::new();
            for (index, row) in payload
                .data
                .get("terms")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .enumerate()
            {
                let id = format!("kyomu-gpa-term:{index}");
                let value = json!({"id":id,"cells":row});
                term_ids.insert(id);
                changed += usize::from(put_read_row::<GpaByTerm>(tx, value, Origin::Kyomu)?);
            }
            changed += mark_missing(tx, "gpa_summary", "kyomu-gpa:", &summary_ids)?;
            changed += mark_missing(tx, "gpa_by_term", "kyomu-gpa-term:", &term_ids)?;
        }
        _ => return Err("unsupported kyomu payload".into()),
    }
    commit_page(tx, payload, Outcome::Complete, None)?;
    Ok(changed)
}

/// Persists a positive observation that an approved 教務 page is not offered
/// to the student now. Existing page-owned rows remain untouched; the key
/// reads as current with outcome `unavailable`, so the UI can tell retained
/// data from a current result.
pub fn record_kyomu_unavailable(
    tx: &Transaction<'_>,
    payload: &KyomuPayload,
) -> Result<(), IngestError> {
    if payload.status != "unavailable" {
        return Err("教務 page is not reported unavailable".into());
    }
    let message = Some(payload.message.as_str()).filter(|message| !message.is_empty());
    commit_page(tx, payload, Outcome::Unavailable, message)
}

fn commit_page(
    tx: &Transaction<'_>,
    payload: &KyomuPayload,
    outcome: Outcome,
    message: Option<&str>,
) -> Result<(), IngestError> {
    if !supported_kyomu_kind(&payload.kind) {
        return Err("unsupported kyomu payload".into());
    }
    sync_state::commit(
        tx,
        &Key::new(Dataset::KyomuPage, payload.kind.as_str()),
        Commit {
            validator: None,
            outcome,
            message,
        },
        app_infra::clock::now(),
    )?;
    Ok(())
}

/// The quarters (`3Q`) a page still lists the course in.
fn registration_quarters(course: &Registration) -> Vec<String> {
    let listed = course.quarters.iter().flatten();
    let mut quarters: Vec<String> = listed
        .filter(|quarter| (1..=4).contains(*quarter))
        .map(|quarter| format!("{quarter}Q"))
        .collect();
    for slot in course.schedule.iter().flatten() {
        if let Some(quarter) = &slot.quarter {
            quarters.push(quarter.clone());
        } else if let Some(raw) = &slot.raw {
            let prefix = raw.split('Q').next().unwrap_or_default();
            let digits: Vec<_> = prefix
                .chars()
                .filter_map(|c| c.to_digit(10))
                .filter(|v| (1..=4).contains(v))
                .collect();
            if let (Some(first), Some(last)) = (digits.first(), digits.last()) {
                quarters.extend((*first..=*last).map(|q| format!("{q}Q")));
            }
        }
    }
    quarters.sort();
    quarters.dedup();
    let inactive = course.inactive_quarters.as_deref().unwrap_or_default();
    quarters.retain(|quarter| !inactive.contains(quarter));
    quarters
}

/// Whether every id (`{prefix}{offering}`) names an offering of `year`: the
/// first four digits of an official offering id are its academic year.
fn rows_of_year(ids: &HashSet<String>, prefix: &str, year: i32) -> bool {
    let year = year.to_string();
    ids.iter().all(|id| {
        id.strip_prefix(prefix)
            .is_some_and(|offering| offering.starts_with(&year))
    })
}

fn expire_registration_scope(
    tx: &Transaction<'_>,
    prefix: &str,
    year: i32,
    quarters: &[Value],
    live: &HashSet<String>,
) -> Result<usize, IngestError> {
    // The current-semester page cannot say anything about a previous semester.
    if quarters.is_empty() {
        return Ok(0);
    }
    let listed = records::<Registration>(
        tx,
        "WHERE t.id LIKE ?1 AND t.missing_since IS NULL",
        [format!("{prefix}{year}%")],
    )?;
    let mut changed = 0;
    for mut course in listed {
        let id = course.meta.id.clone();
        if live.contains(&id) {
            continue;
        }
        let mut removed = registration_quarters(&course);
        removed.retain(|quarter| quarters.contains(&json!(quarter)));
        if removed.is_empty() {
            continue;
        }
        course
            .inactive_quarters
            .get_or_insert_default()
            .extend(removed);
        let row = serde_json::to_value(&course)?;
        changed += usize::from(put_read_row::<Registration>(tx, row, Origin::Kyomu)?);
        if registration_quarters(&course).is_empty() {
            let missing = app_infra::clock::now().to_rfc3339();
            tx.execute(
                "UPDATE registrations SET missing_since=?2 WHERE id=?1",
                params![id, missing],
            )?;
        }
    }
    Ok(changed)
}
