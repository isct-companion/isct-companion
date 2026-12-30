use crate::{
    ingest::lms::IngestError,
    store::{
        resolve_course_id,
        sync_state::{self, Commit},
        versioned::{content_hash, keep_unchanged, put_read_row, Origin},
    },
};
use app_rules::school::kyomu::{registration_scope, RegistrationScope};
use app_rules::{
    freshness::{Dataset, Key, Outcome},
    school::kyomu::{
        declared_credits, gpa_summaries, requirements, supported_kyomu_kind, KyomuPayload,
    },
    workspace::contracts::GpaSummary,
    workspace::school_records::{GpaByTerm, Grade, RegistrationState, RequirementProgress},
};
use rusqlite::{params, OptionalExtension, Transaction};
use serde_json::{json, Value};
use std::collections::HashSet;

/// Fields that say when a row was read, not what it holds: left out of the
/// content hash, so a read that finds the same content writes nothing. The
/// key's own freshness (`dataset_state.fetched_at`) says when it was read.
const READ_TIME_FIELDS: [&str; 1] = ["fetchedAt"];

fn upsert(tx: &Transaction<'_>, table: &str, id: &str, value: &Value) -> Result<bool, IngestError> {
    let mut hashed = value.clone();
    if let Some(object) = hashed.as_object_mut() {
        for field in READ_TIME_FIELDS {
            object.remove(field);
        }
    }
    let hash = content_hash(&hashed)?;
    let old: Option<(String, u64, bool)> = tx
        .query_row(
            &format!("SELECT hash,rev,missing_since IS NOT NULL OR deleted_at IS NOT NULL FROM {table} WHERE id=?1"),
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(IngestError::from)?;
    let timestamp = app_infra::clock::now().to_rfc3339();
    if let Some((stored, _, gone)) = &old {
        if stored == &hash {
            return keep_unchanged(tx, table, id, *gone, &timestamp).map_err(IngestError::from);
        }
    }
    let rev = old.map_or(0, |x| x.1) + 1;
    let mut stored = value.clone();
    if let Some(object) = stored.as_object_mut() {
        object.insert("rev".into(), rev.into());
        object.insert("updatedAt".into(), timestamp.clone().into());
        object.insert("updatedBy".into(), "kyomu".into());
        object.insert("source".into(), json!({"provider":"kyomu"}));
        object.insert("sourceKey".into(), format!("kyomu:default:{table}:{id}").into());
        object.insert("lastSeenAt".into(), timestamp.clone().into());
        object.remove("missingSince");
        object.remove("deletedAt");
    }
    let json = serde_json::to_string(&stored).map_err(IngestError::from)?;
    tx.execute(
        &format!(
            "INSERT INTO {table}
             (id,value,hash,updated_at,updated_by,rev,source,deleted_at,last_seen_at,missing_since)
             VALUES (?1,?2,?3,?4,'kyomu',?5,'kyomu',NULL,?4,NULL)
             ON CONFLICT(id) DO UPDATE SET value=excluded.value,hash=excluded.hash,
               updated_at=excluded.updated_at,updated_by=excluded.updated_by,rev=excluded.rev,
               source=excluded.source,deleted_at=NULL,last_seen_at=excluded.last_seen_at,
               missing_since=NULL"
        ),
        params![id, json, hash, timestamp, rev as i64],
    )
    .map_err(IngestError::from)?;
    Ok(true)
}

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
            changed += tx.execute("INSERT INTO settings(key,value,hash,updated_at,updated_by,rev,source)
                VALUES('kyomuAcademicIdentity',?1,?2,?3,'kyomu',1,'kyomu') ON CONFLICT(key) DO UPDATE SET
                value=excluded.value,hash=excluded.hash,updated_at=excluded.updated_at,rev=settings.rev+1
                WHERE settings.hash<>excluded.hash", params![value,hash,app_infra::clock::now().to_rfc3339()])?;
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
                    o.insert("id".into(), id.clone().into());
                }
                changed += usize::from(upsert(tx, "registrations", &id, &value)?);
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
            for row in &rows {
                let id = row["id"].as_str().unwrap_or_default();
                changed += usize::from(upsert(tx, "registrations", id, row)?);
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

fn registration_quarters(course: &Value) -> Vec<String> {
    let mut quarters = course
        .get("quarters")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|q| {
            q.as_u64()
                .filter(|q| (1..=4).contains(q))
                .map(|q| format!("{q}Q"))
        })
        .collect::<Vec<_>>();
    for slot in course
        .get("schedule")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(quarter) = slot.get("quarter").and_then(Value::as_str) {
            quarters.push(quarter.to_string());
        } else if let Some(raw) = slot.get("raw").and_then(Value::as_str) {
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
    let inactive = course.get("inactiveQuarters").and_then(Value::as_array);
    quarters.retain(|q| inactive.is_none_or(|values| !values.contains(&json!(q))));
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
    let mut statement =
        tx.prepare("SELECT value FROM registrations WHERE id LIKE ?1 AND missing_since IS NULL")?;
    let rows = statement
        .query_map([format!("{prefix}{year}%")], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    drop(statement);
    let mut changed = 0;
    for raw in rows {
        let mut row: Value = serde_json::from_str(&raw)?;
        let id = row["id"].as_str().unwrap_or_default().to_string();
        if live.contains(&id) {
            continue;
        }
        let active = registration_quarters(&row);
        let removed: Vec<_> = active
            .iter()
            .filter(|q| quarters.contains(&json!(q)))
            .map(|q| json!(q))
            .collect();
        if removed.is_empty() {
            continue;
        }
        let mut inactive = row
            .get("inactiveQuarters")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        inactive.extend(removed);
        row["inactiveQuarters"] = json!(inactive);
        changed += usize::from(upsert(tx, "registrations", &id, &row)?);
        if registration_quarters(&row).is_empty() {
            let missing = app_infra::clock::now().to_rfc3339();
            tx.execute("UPDATE registrations SET missing_since=?2,value=json_set(value,'$.missingSince',?2) WHERE id=?1",params![id,missing])?;
        }
    }
    Ok(changed)
}
