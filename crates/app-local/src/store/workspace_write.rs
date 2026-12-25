//! Revision-checked user records and settings within a single workspace transaction.
use super::catalog_store::{catalog_offering_in, catalog_years_in, subject_index_in};
use super::*;
use app_rules::workspace::{course_ids, dates::Term};
use std::cell::RefCell;

/// Saves a user record and answers it as stored, with the stored row it
/// replaced (`None` when it is new).
pub(super) fn put_user_record_change(
    transaction: &rusqlite::Transaction<'_>,
    table: &str,
    value: Value,
    actor: &str,
    expected_rev: Option<u64>,
) -> Result<(Value, Option<Value>), DataError> {
    let rewritten = std::collections::BTreeSet::new();
    put_rewriting(transaction, table, value, (actor, expected_rev), &rewritten)
}

/// [`put_user_record_change`], where the units `rewritten` are written
/// whether or not their value changed (`local_edit::rewrite`).
fn put_rewriting(
    transaction: &rusqlite::Transaction<'_>,
    table: &str,
    mut value: Value,
    (actor, expected_rev): (&str, Option<u64>),
    rewritten: &std::collections::BTreeSet<String>,
) -> Result<(Value, Option<Value>), DataError> {
    if !DataStore::user_table(table) {
        return Err("table is not user-owned".into());
    }
    let catalog_description =
        table == "manual_courses" && app_rules::merge::drafts::is_description(&value);
    let offering_key = (table == "manual_courses" && !catalog_description)
        .then(|| app_rules::merge::drafts::offering_key(&value))
        .flatten();
    let object = value
        .as_object_mut()
        .ok_or_else(|| "record must be an object".to_string())?;
    if let Some(key) = offering_key {
        let own = object
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty());
        let id = course_keys::resolve_or(transaction, &[key], own)?;
        object.insert("id".into(), id.into());
    }
    let requested_id = object
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_string);
    let target_key = object
        .get("targetKey")
        .and_then(Value::as_str)
        .map(str::to_string);
    let overlay_id = if table == "schedule_overrides" && requested_id.is_none() {
        target_key
            .as_deref()
            .map(|target_key| schedule_overrides::effective_id(transaction, target_key))
            .transpose()?
            .flatten()
    } else {
        None
    };
    let id = requested_id
        .or(overlay_id)
        .unwrap_or_else(|| Uuid::now_v7().to_string());
    if table == "manual_courses" && !catalog_description {
        // Known everywhere by its own id (`course_keys`).
        course_keys::resolve_or(transaction, &[course_ids::manual_key(&id)], Some(&id))?;
    }
    let stored: Option<(String, u64)> = transaction
        .query_row(&format!("SELECT value, rev FROM {table} WHERE id=?1"), [&id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .optional()?;
    let (previous, actual) = match stored {
        Some((raw, rev)) => (Some(serde_json::from_str::<Value>(&raw)?), rev),
        None => (None, 0),
    };
    if let Some(expected) = expected_rev.filter(|rev| *rev != actual) {
        return Err(DataError::conflict(format!(
            "revision conflict: {table}/{id} expected {expected}, actual {actual}"
        )));
    }
    object.insert("id".into(), Value::String(id.clone()));
    let updated_at = match (&previous, table) {
        (Some(old), "course_overrides" | "assignment_marks") => {
            app_rules::merge::overlays::edited_after(old, app_infra::clock::now())?
        }
        _ => now(),
    };
    object.entry("source").or_insert_with(|| {
        let provider = if table == "plan_items" && actor == WorkspaceChangeSource::Mcp.actor() {
            "mcp"
        } else {
            "manual"
        };
        json!({"provider":provider})
    });
    object.remove("deletedAt");
    for field in local_edit::VIEW_FIELDS {
        object.remove(*field);
    }
    normalize_optional_nulls(&mut value);
    let device = device_id(transaction, actor)?;
    let changed = local_edit::rewrite(
        table,
        previous.as_ref(),
        &mut value,
        rewritten,
        actual + 1,
        &updated_at,
        &device,
    )?;
    validate_user_record(table, &value)?;
    validate_local_record(table, &value)?;
    // A session record the person's layer could not read is refused here
    // rather than dropped by every read (slotledger `ftq4h5`).
    if table == "session_records" {
        app_rules::schedule::session_diff::check_record(&value)?;
    }
    if let Some(old) = previous.as_ref().filter(|_| !changed) {
        return Ok((old.clone(), previous));
    }
    upsert_row(transaction, table, &value, true)?;
    Ok((value, previous))
}

fn device_id(transaction: &rusqlite::Transaction<'_>, actor: &str) -> Result<String, DataError> {
    Ok(read_setting(transaction, "deviceId")?
        .and_then(|id| id.as_str().map(str::to_owned))
        .unwrap_or_else(|| actor.to_owned()))
}

/// Deletes a user record and answers its tombstone with the row it was.
pub(super) fn delete_user_record_change(
    transaction: &rusqlite::Transaction<'_>,
    table: &str,
    id: &str,
    actor: &str,
    expected_rev: Option<u64>,
) -> Result<Option<(Value, Value)>, DataError> {
    if !DataStore::user_table(table) {
        return Err("table is not user-owned".into());
    }
    let raw: Option<(String, i64)> = transaction
        .query_row(&format!("SELECT value, rev FROM {table} WHERE id=?1"), [id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .optional()
        .map_err(DataError::from)?;
    let Some((raw, revision)) = raw else {
        if let Some(expected) = expected_rev.filter(|expected| *expected != 0) {
            return Err(DataError::conflict(format!(
                "revision conflict: {table}/{id} expected {expected}, actual 0"
            )));
        }
        return Ok(None);
    };
    if let Some(expected) = expected_rev.filter(|expected| *expected != revision as u64) {
        return Err(DataError::conflict(format!(
            "revision conflict: {table}/{id} expected {expected}, actual {revision}"
        )));
    }
    let previous: Value = serde_json::from_str(&raw)
        .map_err(|_| DataError::storage(format!("{table} contains invalid JSON")))?;
    let mut value = previous.clone();
    let timestamp = now();
    value
        .as_object_mut()
        .ok_or_else(|| DataError::storage(format!("{table} contains a non-object record")))?
        .insert("deletedAt".into(), Value::String(timestamp.clone()));
    let device = device_id(transaction, actor)?;
    local_edit::edit(table, Some(&previous), &mut value, revision as u64 + 1, &timestamp, &device)?;
    upsert_row(transaction, table, &value, true)?;
    Ok(Some((value, previous)))
}

#[cfg(feature = "agent")]
pub enum AgentWriteError {
    Disabled,
    Data(DataError),
}

#[cfg(feature = "agent")]
impl From<DataError> for AgentWriteError {
    fn from(error: DataError) -> Self {
        Self::Data(error)
    }
}

/// Narrow database capabilities used by the workspace domain rules, for user
/// intents and agent tools alike. The rules own policy; this type only
/// provides revision-checked persistence inside one IMMEDIATE transaction.
pub struct WorkspaceWrite<'transaction, 'connection> {
    pub(super) transaction: &'transaction rusqlite::Transaction<'connection>,
    actor: &'static str,
    /// Every row this write changed, in order, for an intent that can be
    /// taken back.
    journal: RefCell<Vec<RowChange>>,
}

/// One user row a workspace write changed.
#[derive(Clone, Debug, PartialEq)]
pub struct RowChange {
    pub table: String,
    pub id: String,
    /// As stored before; `None` when the write made it.
    pub before: Option<Value>,
    /// As stored after; a deleted row is its tombstone.
    pub after: Value,
}

impl<'transaction, 'connection> WorkspaceWrite<'transaction, 'connection> {
    pub(super) fn new(
        transaction: &'transaction rusqlite::Transaction<'connection>,
        actor: &'static str,
    ) -> Self {
        Self {
            transaction,
            actor,
            journal: RefCell::default(),
        }
    }
}

impl WorkspaceWrite<'_, '_> {
    /// Where the journal stands now, to read what follows with `changes_since`.
    pub fn journal_mark(&self) -> usize {
        self.journal.borrow().len()
    }

    /// The rows changed since `mark`, in the order they were written.
    pub fn changes_since(&self, mark: usize) -> Vec<RowChange> {
        self.journal
            .borrow()
            .get(mark..)
            .unwrap_or_default()
            .to_vec()
    }

    fn record(&self, table: &str, after: &Value, before: Option<Value>) {
        if before.as_ref() == Some(after) {
            return;
        }
        let id = after["id"].as_str().unwrap_or_default().to_owned();
        self.journal.borrow_mut().push(RowChange {
            table: table.to_owned(),
            id,
            before,
            after: after.clone(),
        });
    }

    /// One stored row of a user table, deleted or not.
    pub fn row(&self, table: &str, id: &str) -> Result<Option<Value>, DataError> {
        if !DataStore::user_table(table) {
            return Err("table is not user-owned".into());
        }
        let sql = format!("SELECT value FROM {table} WHERE id=?1");
        Ok(read_json_rows(self.transaction, table, &sql, [id])?
            .into_iter()
            .next())
    }

    /// The internal course id of a catalog offering (`course_keys`).
    pub fn offering_course_id(
        &self,
        academic_year: i32,
        offering_id: &str,
    ) -> Result<String, DataError> {
        offering_course_id(self.transaction, academic_year, offering_id)
    }

    pub fn put(
        &self,
        table: &str,
        value: Value,
        expected_rev: Option<u64>,
    ) -> Result<Value, DataError> {
        let (stored, before) =
            put_user_record_change(self.transaction, table, value, self.actor, expected_rev)?;
        self.record(table, &stored, before);
        Ok(stored)
    }

    /// [`Self::put`], where the units `rewritten` count as written though
    /// their value stays: a choice that decides them with the rest.
    pub fn put_rewriting(
        &self,
        table: &str,
        value: Value,
        expected_rev: Option<u64>,
        rewritten: &std::collections::BTreeSet<String>,
    ) -> Result<Value, DataError> {
        let (stored, before) =
            put_rewriting(self.transaction, table, value, (self.actor, expected_rev), rewritten)?;
        self.record(table, &stored, before);
        Ok(stored)
    }

    pub fn delete(
        &self,
        table: &str,
        id: &str,
        expected_rev: Option<u64>,
    ) -> Result<Option<Value>, DataError> {
        let deleted =
            delete_user_record_change(self.transaction, table, id, self.actor, expected_rev)?;
        Ok(deleted.map(|(tombstone, before)| {
            self.record(table, &tombstone, Some(before));
            tombstone
        }))
    }

    /// Stores a record that comes with its own id, revision and write
    /// history, as a merged copy does: merged field by field into the one
    /// stored under its id. Nothing is restamped, so it is no local edit.
    pub fn adopt(&self, table: &str, row: Value) -> Result<(), DataError> {
        if !DataStore::user_table(table) {
            return Err("table is not user-owned".into());
        }
        validate_user_record(table, &row)?;
        // A removed record names no lesson the rules need to read.
        if table == "session_records" && !row["deletedAt"].is_string() {
            app_rules::schedule::session_diff::check_record(&row)?;
        }
        let id = string_field(&row, "id")?.to_owned();
        let held: Option<Value> = self
            .transaction
            .query_row(&format!("SELECT value FROM {table} WHERE id=?1"), [&id], |stored| {
                stored.get::<_, String>(0)
            })
            .optional()?
            .map(|raw| serde_json::from_str(&raw))
            .transpose()?;
        let merged = held.as_ref().map_or_else(
            || row.clone(),
            |held| app_rules::merge::edit_history::merge(table, held, &row),
        );
        if held.as_ref() != Some(&merged) {
            upsert_row(self.transaction, table, &merged, true)?;
        }
        Ok(())
    }

    /// Every stored row of a user table, deleted ones included.
    pub fn rows(&self, table: &str) -> Result<Vec<Value>, DataError> {
        if !DataStore::user_table(table) {
            return Err("table is not user-owned".into());
        }
        read_rows(self.transaction, table)
    }

    pub fn dismiss_announcement(&self, id: &str) -> Result<(), DataError> {
        let key = DISMISSED;
        let current = read_setting(self.transaction, key)?.unwrap_or(Value::Null);
        if let Some(dismissed) = crate::store::announcements::dismissing(
            self.transaction,
            &current,
            id,
            app_infra::clock::now(),
        )? {
            self.save_setting(key, &dismissed)?;
        }
        Ok(())
    }

    /// `DataStore::catalog_years`, inside this write.
    pub fn catalog_years(&self, year: u16) -> Result<app_rules::finder::CatalogYears, DataError> {
        catalog_years_in(self.transaction, year)
    }

    pub fn catalog_row(&self, id: &str) -> Result<Option<Value>, DataError> {
        catalog_offering_in(self.transaction, id)
    }

    /// `DataStore::subject_index`, inside this write.
    pub fn subject_index(&self) -> Result<app_rules::school::subjects::SubjectIndex, DataError> {
        subject_index_in(self.transaction)
    }

    pub fn save_setting(&self, key: &str, value: &Value) -> Result<(), DataError> {
        if !matches!(
            key,
            "selectedTerm"
                | "terms"
                | "academicProfile"
                | "classGroups"
                | "devicePreferences"
                | "cloud"
                | "importStatus"
                | "recentSeen"
                | DISMISSED
                | "syncStatus"
                | "logs"
        ) && synced_preference(key).is_none()
        {
            return Err("setting key is not writable".into());
        }
        let retired;
        let value = if key == "cloud" {
            retired = retire_providers(value);
            &retired
        } else {
            value
        };
        // New selections must be readable. Imports still accept the old
        // settings so merge::shown can recover the rest of the workspace.
        match key {
            "selectedTerm" => {
                Term::parse(value.as_str().unwrap_or_default())?;
            }
            "terms" => {
                for term in value.as_array().ok_or("terms must be an array")? {
                    Term::parse(term.as_str().unwrap_or_default())?;
                }
            }
            _ => {}
        }
        validate_setting(key, value)?;
        let actor = read_setting(self.transaction, "deviceId")?
            .and_then(|value| value.as_str().map(str::to_string))
            .unwrap_or_else(|| self.actor.to_string());
        save_setting(self.transaction, key, value, &actor).map(|_| ())
    }

    pub fn save_settings(&self, settings: &Value) -> Result<(), DataError> {
        validate_settings(settings)?;
        let (synced, device, cloud) = settings_parts(settings);
        // Only a preference that changed gets a new revision: an unchanged
        // one must not outrank another device's edit of it in a merge.
        let defaults = empty_workspace();
        for (key, pointer, value) in synced {
            let stored = read_setting(self.transaction, key)?.unwrap_or_else(|| {
                defaults["settings"]
                    .pointer(pointer)
                    .cloned()
                    .unwrap_or(Value::Null)
            });
            if value != stored {
                self.save_setting(key, &value)?;
            }
        }
        self.save_setting("devicePreferences", &device)?;
        self.save_setting("cloud", &cloud)
    }
}
