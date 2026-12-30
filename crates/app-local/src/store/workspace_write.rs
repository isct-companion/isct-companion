//! Revision-checked user records and settings within a single workspace transaction.
use super::catalog_store::catalog_offering_in;
use super::*;
use app_rules::merge::old_copy::OldEdit;
use app_rules::workspace::backup::USER_BACKUP_TABLES;
use app_rules::workspace::checks::current_shape;
use app_rules::workspace::fields::Written;
use app_rules::workspace::records::{content_value, not_deleted};
use app_rules::workspace::{course_ids, dates::Term};

pub(super) fn put_user_record_in_transaction(
    transaction: &rusqlite::Transaction<'_>,
    cache: &user_document::Cache,
    table: &str,
    value: Value,
    actor: &str,
    expected_rev: Option<u64>,
) -> Result<Value, DataError> {
    put_rewriting(transaction, cache, table, value, (actor, expected_rev), &BTreeSet::new())
}

/// [`put_user_record_in_transaction`], where the units `rewritten` are
/// written whether or not their value changed (`local_edit::changes`).
fn put_rewriting(
    transaction: &rusqlite::Transaction<'_>,
    cache: &user_document::Cache,
    table: &str,
    mut value: Value,
    (actor, expected_rev): (&str, Option<u64>),
    rewritten: &BTreeSet<String>,
) -> Result<Value, DataError> {
    if !DataStore::user_table(table) {
        return Err("table is not user-owned".into());
    }
    let described = table == "manual_courses" && app_rules::merge::drafts::is_description(&value);
    let offering_key = (table == "manual_courses" && !described)
        .then(|| app_rules::merge::drafts::offering_key(&value))
        .flatten();
    let object = value
        .as_object_mut()
        .ok_or_else(|| "record must be an object".to_string())?;
    let requested = object
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_owned);
    let mut id = requested
        .clone()
        .unwrap_or_else(|| Uuid::now_v7().to_string());
    if let Some(key) = offering_key {
        id = course_keys::resolve_or(transaction, &[key], requested.as_deref())?;
    }
    if table == "manual_courses" && !described {
        // Known everywhere by its own id (`course_keys`).
        course_keys::resolve_or(transaction, &[course_ids::manual_key(&id)], Some(&id))?;
    }
    object.insert("id".into(), id.into());
    let id = app_rules::merge::units::identity(table, &value)
        .ok_or_else(|| format!("a record of {table} does not say what it is about"))?;
    value["id"] = id.as_str().into();
    user_document::refresh(transaction)?;
    let mut previous = read_row(transaction, table, &id)?;
    // An edit can change what its record is about, which is then another
    // record: what this version cannot read of the old one goes with it.
    let mut renamed = match &requested {
        Some(requested) if *requested != id => {
            read_row(transaction, table, requested)?.filter(not_deleted)
        }
        _ => None,
    };
    check_revision(table, &id, renamed.as_ref().or(previous.as_ref()), expected_rev)?;
    if let Some(object) = value.as_object_mut() {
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
    }
    normalize_optional_nulls(&mut value);
    let mut value = current_shape(table, value);
    let device = device_id(transaction, actor)?;
    value["rev"] = (previous.as_ref().map_or(0, revision) + 1).into();
    value["updatedAt"] = now().into();
    value["updatedBy"] = device.as_str().into();
    validate_user_record(table, &value)?;
    validate_local_record(table, &value)?;
    if let Some(known) = user_tables::find(table) {
        value = (known.known)(&value)?;
    }
    // A session record the person's layer could not read is refused here
    // rather than dropped by every read (slotledger `ftq4h5`).
    if table == "session_records" {
        app_rules::schedule::session_diff::check_record(&value)?;
    }
    if !USER_BACKUP_TABLES.contains(&table) {
        let same = |old: &Value| content_value(old) == content_value(&value);
        return match previous {
            Some(old) if not_deleted(&old) && same(&old) => Ok(old),
            _ => upsert_row(transaction, table, &value, true).map(|_| value),
        };
    }
    let mut doc = cache.take(transaction)?;
    let held = user_document::held_for_edit(transaction, &mut doc, table, renamed.is_some())?;
    // A rename can have a readable source and an unreadable destination.
    if previous.is_none() {
        user_document::check_unread(&mut doc, table, &id, &held)?;
    }
    if user_tables::find(table).is_some() {
        for row in previous.iter_mut().chain(renamed.iter_mut()) {
            user_document::complete_row(transaction, &mut doc, table, &held, row)?;
        }
    }
    let mut next = user_document::units(transaction, table, &value)?;
    if let Some(edited) = renamed.as_ref().or(previous.as_ref()) {
        let edited = user_document::synced(transaction, table, edited)?;
        local_edit::keep_unread(table, &edited, &mut next);
    }
    let mut edits = user_document::edits(
        transaction,
        table,
        held.get(&id),
        previous.as_ref(),
        (&value, next),
        rewritten,
    )?;
    if let Some(renamed) = &renamed {
        let own = string_field(renamed, "id")?;
        edits.push(user_document::deletion(transaction, table, own, held.get(own), renamed)?);
    }
    cache.write(transaction, doc, edits, &device)?;
    read_row(transaction, table, &id)?
        .ok_or_else(|| DataError::storage(format!("the written record of {table} is missing")))
}

pub(super) fn read_row(
    transaction: &rusqlite::Transaction<'_>,
    table: &str,
    id: &str,
) -> Result<Option<Value>, DataError> {
    if let Some(known) = user_tables::find(table) {
        return Ok((known.rows)(transaction, Some(id))?.pop());
    }
    let sql = format!("SELECT value FROM {table} WHERE id=?1");
    Ok(read_json_rows(transaction, table, &sql, [id])?.pop())
}

pub(super) fn revision(row: &Value) -> u64 {
    row["rev"].as_u64().unwrap_or(0)
}

fn check_revision(
    table: &str,
    id: &str,
    row: Option<&Value>,
    expected: Option<u64>,
) -> Result<(), DataError> {
    let actual = row.map_or(0, revision);
    match expected {
        Some(expected) if expected != actual => Err(DataError::conflict(format!(
            "revision conflict: {table}/{id} expected {expected}, actual {actual}"
        ))),
        _ => Ok(()),
    }
}

pub(super) fn device_id(
    transaction: &rusqlite::Transaction<'_>,
    actor: &str,
) -> Result<String, DataError> {
    Ok(read_setting(transaction, "deviceId")?
        .and_then(|id| id.as_str().map(str::to_owned))
        .unwrap_or_else(|| actor.to_owned()))
}

pub(super) fn delete_user_record_in_transaction(
    transaction: &rusqlite::Transaction<'_>,
    cache: &user_document::Cache,
    table: &str,
    id: &str,
    actor: &str,
    expected_rev: Option<u64>,
) -> Result<Option<Value>, DataError> {
    if !DataStore::user_table(table) {
        return Err("table is not user-owned".into());
    }
    user_document::refresh(transaction)?;
    let row = read_row(transaction, table, id)?;
    check_revision(table, id, row.as_ref(), expected_rev)?;
    let Some(mut row) = row else {
        return Ok(None);
    };
    let device = device_id(transaction, actor)?;
    if !USER_BACKUP_TABLES.contains(&table) {
        row["rev"] = (revision(&row) + 1).into();
        row["updatedAt"] = now().into();
        row["updatedBy"] = device.into();
        row["deletedAt"] = row["updatedAt"].clone();
        upsert_row(transaction, table, &row, true)?;
        return Ok(Some(row));
    }
    let mut doc = cache.take(transaction)?;
    let held = user_document::held_for_edit(transaction, &mut doc, table, false)?;
    let edit = user_document::deletion(transaction, table, id, held.get(id), &row)?;
    cache.write(transaction, doc, vec![edit], &device)?;
    read_row(transaction, table, id)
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
    pub(super) cache: &'transaction user_document::Cache,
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
        put_user_record_in_transaction(
            self.transaction,
            self.cache,
            table,
            value,
            self.actor,
            expected_rev,
        )
    }

    /// [`Self::put`], where the units `rewritten` count as written though
    /// their value stays: a choice that decides them with the rest.
    pub fn put_rewriting(
        &self,
        table: &str,
        value: Value,
        expected_rev: Option<u64>,
        rewritten: &BTreeSet<String>,
    ) -> Result<Value, DataError> {
        put_rewriting(
            self.transaction,
            self.cache,
            table,
            value,
            (self.actor, expected_rev),
            rewritten,
        )
    }

    pub fn delete(
        &self,
        table: &str,
        id: &str,
        expected_rev: Option<u64>,
    ) -> Result<Option<Value>, DataError> {
        delete_user_record_in_transaction(
            self.transaction,
            self.cache,
            table,
            id,
            self.actor,
            expected_rev,
        )
    }

    /// The records of `table` that have a row, deleted ones included, each
    /// whole as the document has it, `legacyId` too, with when its fields were
    /// written.
    pub(super) fn written_rows(&self, table: &str) -> Result<Vec<(Value, Written)>, DataError> {
        user_document::refresh(self.transaction)?;
        let mut doc = self.cache.take(self.transaction)?;
        let mut held = user_document::rows_of(self.transaction, &mut doc, table)?;
        self.cache.keep(self.transaction, doc)?;
        let rows = self.rows(table)?.into_iter().filter_map(|row| {
            let mut held = held.remove(row["id"].as_str()?)?;
            held.row["rev"] = row["rev"].clone();
            Some((held.row, held.record.written()))
        });
        Ok(rows.collect())
    }

    /// Merges edits that come with the time they were made at, as a
    /// conversion's do, into the document. They are no edit made now.
    /// With `restored` they are part of a restore (`user_document::adopt`).
    pub(super) fn adopt(
        &self,
        edits: Vec<(Value, Vec<OldEdit>)>,
        restored: bool,
    ) -> Result<(), DataError> {
        let device = restored.then(|| device_id(self.transaction, self.actor));
        user_document::adopt(self.transaction, edits, device.transpose()?.as_deref())
    }

    /// Every stored row of a user table, deleted ones included.
    pub fn rows(&self, table: &str) -> Result<Vec<Value>, DataError> {
        if !DataStore::user_table(table) {
            return Err("table is not user-owned".into());
        }
        user_document::refresh(self.transaction)?;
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
        let device = device_id(self.transaction, self.actor)?;
        records::save_with_cache(self.transaction, key, value, &device, self.cache)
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
