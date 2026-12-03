use super::*;

impl DataStore {
    pub fn catalog_upsert_offerings(&self, offerings: &[Value]) -> Result<usize, DataError> {
        for offering in offerings {
            string_field(offering, "id")?;
        }
        self.write(None, |transaction| {
            let mut changed = 0;
            for offering in offerings {
                changed += usize::from(upsert_offering_in(transaction, offering)?);
            }
            Ok(changed)
        })
    }

    /// Merges offerings inside the caller's transaction, so a course file
    /// commits its rows and its freshness together.
    pub(crate) fn catalog_upsert_offerings_in(
        transaction: &Transaction<'_>,
        offerings: &[Value],
    ) -> Result<usize, DataError> {
        for offering in offerings {
            string_field(offering, "id")?;
        }
        let mut changed = 0;
        for offering in offerings {
            changed += usize::from(upsert_offering_in(transaction, offering)?);
        }
        Ok(changed)
    }

    /// The `dataset_state` rows of these keys, in order.
    pub(crate) fn catalog_key_states(
        &self,
        keys: &[crate::sync_state::Key],
    ) -> Result<Vec<Option<crate::sync_state::KeyState>>, DataError> {
        let connection = self.open()?;
        keys.iter()
            .map(|key| crate::sync_state::get(&connection, key))
            .collect()
    }

    /// The official search form's filter choices last captured for `year`,
    /// or an empty list. Device-local public metadata, never backed up.
    pub fn kyomu_search_options(&self, year: u16) -> Result<Value, DataError> {
        Ok(read_setting(&*self.open()?, &search_options_setting(year))?
            .unwrap_or_else(|| json!([])))
    }

    /// Which subject each code belongs to, merges followed
    /// (`d/ty6xqz`); empty until the registry is read.
    pub fn subject_index(&self) -> Result<crate::course_query::SubjectIndex, DataError> {
        let connection = self.open()?;
        let mut statement = connection.prepare("SELECT id, merged_into FROM subjects")?;
        let merged = statement
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let mut statement = connection.prepare("SELECT code, subject_id FROM subject_codes")?;
        let codes = statement
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(crate::course_query::SubjectIndex::new(merged, codes))
    }

    /// The latest commit to the subject registry, for caches built from it.
    pub(crate) fn subject_version(&self) -> u64 {
        self.table_versions.latest(["subjects", "subject_codes"])
    }
}

/// The stored copy of each course file of `year`.
pub(crate) fn known_course_files(
    connection: &Connection,
    year: i32,
) -> Result<crate::subscriptions::KnownCourseFiles, DataError> {
    let mut statement =
        connection.prepare("SELECT source, hash, rows FROM catalog_files WHERE year=?1")?;
    let files = statement
        .query_map([year], |row| {
            Ok((
                row.get::<_, String>(0)?,
                (
                    row.get::<_, String>(1)?,
                    usize::try_from(row.get::<_, i64>(2)?).unwrap_or(0),
                ),
            ))
        })?
        .collect::<Result<_, _>>()?;
    Ok(files)
}

fn search_options_setting(year: u16) -> String {
    format!("kyomuSearchOptions:{year}")
}

/// Bookkeeping fields every write sets anew; they do not make a row differ.
const ROW_METADATA: [&str; 4] = ["rev", "updatedAt", "updatedBy", "lastSeenAt"];

fn same_content(incoming: &Value, stored: &Value) -> bool {
    let strip = |value: &Value| {
        let mut value = value.clone();
        if let Some(object) = value.as_object_mut() {
            for field in ROW_METADATA {
                object.remove(field);
            }
        }
        value
    };
    strip(incoming) == strip(stored)
}

/// Merges one offering into `offerings` and its search index.
fn upsert_offering_in(transaction: &Transaction<'_>, offering: &Value) -> Result<bool, DataError> {
    let mut offering = offering.clone();
    let offering_id = string_field(&offering, "id")?.to_string();
    let existing: Option<String> = transaction
        .query_row(
            "SELECT value FROM offerings WHERE id=?1",
            [&offering_id],
            |row| row.get(0),
        )
        .optional()?;
    let existing = existing
        .map(|raw| serde_json::from_str::<Value>(&raw))
        .transpose()?;
    let timestamp = now();
    // A source that lists a row again brings it back from missing; a row
    // whose content did not change is not written.
    let revived = transaction.execute(
        "UPDATE offerings SET missing_since=NULL WHERE id=?1 AND missing_since IS NOT NULL",
        [&offering_id],
    )? > 0;
    if existing
        .as_ref()
        .is_some_and(|existing| same_content(&offering, existing))
    {
        return Ok(revived);
    }
    let object = offering
        .as_object_mut()
        .ok_or_else(|| "offering must be an object".to_string())?;
    object.entry("rev").or_insert(Value::from(1));
    object
        .entry("updatedAt")
        .or_insert(Value::String(timestamp.clone()));
    object
        .entry("updatedBy")
        .or_insert(Value::String("catalog".into()));
    object
        .entry("lastSeenAt")
        .or_insert(Value::String(timestamp.clone()));
    serde_json::from_value::<crate::contracts::Offering>(offering.clone())
        .map_err(|error| format!("offering validation failed: {error}"))?;
    let changed = upsert_row(transaction, "offerings", &offering, true)?;
    index_offering(transaction, &offering)?;
    Ok(changed || revived)
}

/// Replaces one offering's search index row.
fn index_offering(transaction: &Transaction<'_>, offering: &Value) -> Result<(), DataError> {
    let id = string_field(offering, "id")?;
    let code = offering
        .get("code")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let title_ja = offering
        .pointer("/title/ja")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let title_en = offering
        .pointer("/title/en")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let instructors_ja = offering
        .get("instructors")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|name| name.get("ja").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join(" ");
    let instructors_en = offering
        .get("instructors")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|name| name.get("en").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join(" ");
    transaction
        .execute("DELETE FROM offerings_fts WHERE offering_id=?1", [id])
        .map_err(DataError::from)?;
    transaction
        .execute(
            "INSERT INTO offerings_fts
                     (offering_id, code, title_ja, title_en, instructors_ja, instructors_en)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, code, title_ja, title_en, instructors_ja, instructors_en],
        )
        .map_err(DataError::from)?;
    Ok(())
}

impl DataStore {
    pub fn catalog_search(&self, query: &str) -> Result<Vec<Value>, DataError> {
        let connection = self.open()?;
        if query.trim().is_empty() {
            return catalog_list(&connection);
        }
        let expression = query
            .split_whitespace()
            .map(|token| format!("\"{}\"", token.replace('"', "\"\"")))
            .map(|token| format!("{token}*"))
            .collect::<Vec<_>>()
            .join(" ");
        let mut statement = connection
            .prepare(
                "SELECT o.value FROM offerings_fts f
                 JOIN offerings o ON o.id=f.offering_id AND o.deleted_at IS NULL AND o.missing_since IS NULL
                 WHERE offerings_fts MATCH ?1
                 ORDER BY rank LIMIT 100",
            )
            .map_err(DataError::from)?;
        let rows = statement
            .query_map([expression], |row| row.get::<_, String>(0))
            .map_err(DataError::from)?
            .map(|row| {
                serde_json::from_str(&row.map_err(DataError::from)?)
                    .map_err(|_| DataError::storage("offering contains invalid JSON"))
            })
            .collect();
        rows
    }

    /// The live offerings of one academic year through `offerings_by_year`,
    /// ordered by their stored text as [`Self::catalog_search`] lists them.
    pub fn catalog_year(&self, year: u16) -> Result<Vec<Value>, DataError> {
        let connection = self.open()?;
        let mut statement = connection
            .prepare(
                "SELECT value FROM offerings
                 WHERE year=?1 AND deleted_at IS NULL AND missing_since IS NULL
                 ORDER BY value",
            )
            .map_err(DataError::from)?;
        let rows = statement
            .query_map([year], |row| row.get::<_, String>(0))
            .map_err(DataError::from)?
            .map(|row| {
                serde_json::from_str(&row.map_err(DataError::from)?)
                    .map_err(|_| DataError::storage("catalog row contains invalid JSON"))
            })
            .collect();
        rows
    }

    pub fn catalog_offering(&self, id: &str) -> Result<Option<Value>, DataError> {
        let connection = self.open()?;
        catalog_offering_in(&connection, id)
    }
}
