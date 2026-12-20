//! Revision-checked user records and settings within a single workspace transaction.
use super::catalog_store::catalog_offering_in;
use super::*;
use app_rules::workspace::{course_ids, dates::Term};

pub(super) fn put_user_record_in_transaction(
    transaction: &rusqlite::Transaction<'_>,
    table: &str,
    mut value: Value,
    actor: &str,
    expected_rev: Option<u64>,
) -> Result<Value, DataError> {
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
    object.remove("editVersion");
    object.remove("overlayId");
    object.remove(HISTORY);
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
        .query_row(
            &format!("SELECT value, rev FROM {table} WHERE id=?1"),
            [&id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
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
    object.insert("rev".into(), Value::from(actual + 1));
    let updated_at = match (&previous, table) {
        (Some(old), "course_overrides" | "assignment_marks") => {
            app_rules::merge::overlays::edited_after(old, app_infra::clock::now())?
        }
        _ => now(),
    };
    object.insert("updatedAt".into(), Value::String(updated_at));
    object.insert(
        "updatedBy".into(),
        read_setting(transaction, "deviceId")?.unwrap_or_else(|| Value::String(actor.to_string())),
    );
    object.entry("source").or_insert_with(|| {
        let provider = if table == "plan_items" && actor == WorkspaceChangeSource::Mcp.actor() {
            "mcp"
        } else {
            "manual"
        };
        json!({"provider":provider})
    });
    object.remove("deletedAt");
    normalize_optional_nulls(&mut value);
    let mut value = current_shape(table, value)?;
    validate_user_record(table, &value)?;
    validate_local_record(table, &value)?;
    if let Some(old) = previous
        .as_ref()
        .filter(|old| app_rules::merge::cloud::same_content(old, &value))
    {
        return Ok(old.clone());
    }
    record_edit(table, previous.as_ref(), &mut value);
    upsert_row(transaction, table, &value, true)?;
    Ok(value)
}

/// Records which fields an edit changed, for the tables that sync.
fn record_edit(table: &str, previous: Option<&Value>, next: &mut Value) {
    if USER_BACKUP_TABLES.contains(&table) {
        app_rules::merge::edit_history::record(table, previous, next);
    }
}

pub(super) fn delete_user_record_in_transaction(
    transaction: &rusqlite::Transaction<'_>,
    table: &str,
    id: &str,
    actor: &str,
    expected_rev: Option<u64>,
) -> Result<Option<Value>, DataError> {
    if !DataStore::user_table(table) {
        return Err("table is not user-owned".into());
    }
    let raw: Option<(String, i64)> = transaction
        .query_row(
            &format!("SELECT value, rev FROM {table} WHERE id=?1"),
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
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
    let object = value
        .as_object_mut()
        .ok_or_else(|| DataError::storage(format!("{table} contains a non-object record")))?;
    object.insert("rev".into(), Value::from(revision + 1));
    object.insert("updatedAt".into(), Value::String(timestamp.clone()));
    object.insert(
        "updatedBy".into(),
        read_setting(transaction, "deviceId")?.unwrap_or_else(|| Value::String(actor.to_string())),
    );
    object.insert("deletedAt".into(), Value::String(timestamp));
    record_edit(table, Some(&previous), &mut value);
    upsert_row(transaction, table, &value, true)?;
    Ok(Some(value))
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
    pub(super) actor: &'static str,
}

impl WorkspaceWrite<'_, '_> {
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
        put_user_record_in_transaction(self.transaction, table, value, self.actor, expected_rev)
    }

    pub fn delete(
        &self,
        table: &str,
        id: &str,
        expected_rev: Option<u64>,
    ) -> Result<Option<Value>, DataError> {
        delete_user_record_in_transaction(self.transaction, table, id, self.actor, expected_rev)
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

    pub fn catalog_row(&self, id: &str) -> Result<Option<Value>, DataError> {
        catalog_offering_in(self.transaction, id)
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
