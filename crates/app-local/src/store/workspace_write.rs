//! Revision-checked user records and settings within a single workspace transaction.
use super::catalog_store::catalog_offering_in;
use super::record::upsert;
use super::record_json::to_row;
use super::views::StoredSettings;
use super::*;
use app_rules::merge::old_copy::OldEdit;
use app_rules::workspace::contracts::{Offering, SyncMeta};
use app_rules::workspace::dates::Term;
use app_rules::workspace::fields::Written;

/// Refuses a write of a record that is no longer at the revision `expected`.
fn check_revision<R: UserRecord>(
    id: &str,
    stored: Option<&R>,
    expected: Option<u64>,
) -> Result<(), DataError> {
    let actual = stored.map_or(0, |record| record.meta().rev);
    match expected {
        Some(expected) if expected != actual => Err(DataError::conflict(format!(
            "revision conflict: {}/{id} expected {expected}, actual {actual}",
            R::TABLE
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

    /// The record `id`, deleted or not.
    pub fn find<R: UserRecord>(&self, id: &str) -> Result<Option<R>, DataError> {
        user_document::refresh(self.transaction)?;
        user_tables::find(self.transaction, id)
    }

    /// Every record of its kind, deleted ones included.
    pub fn all<R: UserRecord>(&self) -> Result<Vec<R>, DataError> {
        user_document::refresh(self.transaction)?;
        user_tables::all(self.transaction)
    }

    /// Saves a record under its id, or under a new one when it has none, and
    /// returns it as stored. Only the fields that differ from what is stored
    /// count as edited.
    pub fn save<R: UserRecord>(&self, record: &R) -> Result<R, DataError> {
        self.save_rewriting(record, None, &BTreeSet::new())
    }

    /// [`Self::save`], refused when the record is not at the revision it was
    /// read at.
    pub fn save_read<R: UserRecord>(&self, record: &R, rev: Option<u64>) -> Result<R, DataError> {
        self.save_rewriting(record, rev, &BTreeSet::new())
    }

    /// [`Self::save_read`], where the units `rewritten` count as written though
    /// their value stays: a choice that decides them with the rest.
    pub fn save_rewriting<R: UserRecord>(
        &self,
        record: &R,
        expected_rev: Option<u64>,
        rewritten: &BTreeSet<String>,
    ) -> Result<R, DataError> {
        let id = self.id_of(record)?;
        user_document::refresh(self.transaction)?;
        let before: Option<R> = user_tables::find(self.transaction, &id)?;
        // An edit can change what its record is about, which is then another
        // record: what this version cannot read of the old one goes with it.
        let renamed: Option<R> = match record.given_id().filter(|given| *given != id) {
            Some(given) => user_tables::find(self.transaction, &given)?,
            None => None,
        };
        let renamed = renamed.filter(|record| !record.is_deleted());

        check_revision(&id, renamed.as_ref().or(before.as_ref()), expected_rev)?;
        let next = self.stamped(record, id, before.as_ref())?;
        next.check()?;

        if R::SYNCED {
            self.edit_document(&next, before, renamed, rewritten)
        } else {
            self.write_here(next, before)
        }
    }

    /// Deletes the record `id`, at the revision it was read at, and returns it
    /// as deleted; none when there is none.
    pub fn delete<R: UserRecord>(
        &self,
        id: &str,
        expected_rev: Option<u64>,
    ) -> Result<Option<R>, DataError> {
        user_document::refresh(self.transaction)?;
        let before: Option<R> = user_tables::find(self.transaction, id)?;
        check_revision(id, before.as_ref(), expected_rev)?;
        let Some(before) = before else {
            return Ok(None);
        };

        if !R::SYNCED {
            let mut gone = self.stamped(&before, id.to_owned(), Some(&before))?;
            gone.meta_mut().deleted_at = Some(gone.meta().updated_at.clone());
            upsert(self.transaction, &gone)?;
            return Ok(Some(gone));
        }

        let device = device_id(self.transaction, self.actor)?;
        let mut doc = self.cache.take(self.transaction)?;
        let held = user_document::held_for_edit(self.transaction, &mut doc, R::TABLE, false)?;
        let row = to_row::<R, false>(&before)?;
        let edit = user_document::deletion(self.transaction, R::TABLE, id, held.get(id), &row)?;
        self.cache
            .write(self.transaction, doc, vec![edit], &device)?;
        user_tables::find(self.transaction, id)
    }

    /// The id every device gives the record.
    fn id_of<R: UserRecord>(&self, record: &R) -> Result<String, DataError> {
        let mut row = to_row::<R, false>(record)?;
        row["id"] = record.local_id(self.transaction)?.into();
        let id = app_rules::merge::units::identity(R::TABLE, &row);
        id.ok_or_else(|| format!("a record of {} does not say what it is about", R::TABLE).into())
    }

    /// `record` as the write that follows `before` stores it.
    fn stamped<R: UserRecord>(
        &self,
        record: &R,
        id: String,
        before: Option<&R>,
    ) -> Result<R, DataError> {
        let mut next = record.clone();
        next.clear_skipped();
        let meta = next.meta_mut();
        meta.id = id;
        meta.rev = before.map_or(0, |before| before.meta().rev) + 1;
        meta.updated_at = now();
        meta.updated_by = device_id(self.transaction, self.actor)?;
        meta.deleted_at = None;
        Ok(next)
    }

    /// Stores what no document holds.
    fn write_here<R: UserRecord>(&self, next: R, before: Option<R>) -> Result<R, DataError> {
        let content = |record: &R| {
            let mut record = record.clone();
            *record.meta_mut() = SyncMeta::default();
            record
        };
        if let Some(before) = before.filter(|before| !before.is_deleted()) {
            if content(&before) == content(&next) {
                return Ok(before);
            }
        }
        upsert(self.transaction, &next)?;
        Ok(next)
    }

    /// Writes what `next` changes of the record into the document, which
    /// generates its row.
    fn edit_document<R: UserRecord>(
        &self,
        next: &R,
        before: Option<R>,
        renamed: Option<R>,
        rewritten: &BTreeSet<String>,
    ) -> Result<R, DataError> {
        let (tx, table, id) = (self.transaction, R::TABLE, next.meta().id.as_str());
        let mut doc = self.cache.take(tx)?;
        let held = user_document::held_for_edit(tx, &mut doc, table, renamed.is_some())?;
        // A rename can have a readable source and an unreadable destination.
        if before.is_none() {
            user_document::check_unread(&mut doc, table, id, &held)?;
        }
        let mut whole = |record: Option<R>| {
            let whole = record
                .map(|record| user_document::whole_row(tx, &mut doc, table, &held, record.meta()));
            whole.transpose()
        };
        let (before, renamed) = (whole(before)?, whole(renamed)?);

        let row = to_row::<R, false>(next)?;
        let mut units = user_document::units(tx, table, &row)?;
        if let Some(edited) = renamed.as_ref().or(before.as_ref()) {
            let edited = user_document::synced(tx, table, edited)?;
            local_edit::keep_unread(table, &edited, &mut units);
        }
        let (held_here, before) = (held.get(id), before.as_ref());
        let mut edits =
            user_document::edits(tx, table, held_here, before, (&row, units), rewritten)?;
        if let Some(renamed) = &renamed {
            let own = string_field(renamed, "id")?;
            edits.push(user_document::deletion(tx, table, own, held.get(own), renamed)?);
        }

        self.cache.write(tx, doc, edits, &next.meta().updated_by)?;
        user_tables::find(tx, id)?
            .ok_or_else(|| DataError::storage(format!("the written record of {table} is missing")))
    }

    /// The records of a kind that have a row, deleted ones included, each whole
    /// as the document has it, `legacyId` too, with when its fields were
    /// written.
    pub(super) fn written_rows<R: UserRecord>(&self) -> Result<Vec<(Value, Written)>, DataError> {
        user_document::refresh(self.transaction)?;
        let mut doc = self.cache.take(self.transaction)?;
        let mut held = user_document::rows_of(self.transaction, &mut doc, R::TABLE)?;
        self.cache.keep(self.transaction, doc)?;
        let rows = self.all::<R>()?.into_iter().filter_map(|record| {
            let mut held = held.remove(&record.meta().id)?;
            held.row["rev"] = record.meta().rev.into();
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

    /// The settings, the profile, the class groups and the import status as they
    /// are stored: a change of one keeps what a newer version stored in it.
    pub fn stored_settings(&self) -> Result<Value, DataError> {
        Ok(StoredSettings::read(self.transaction)?.document)
    }

    /// A live offering of the catalog.
    pub fn offering(&self, id: &str) -> Result<Option<Offering>, DataError> {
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
        let defaults = empty_document();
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
