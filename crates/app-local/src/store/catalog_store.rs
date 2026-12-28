use super::*;
use app_rules::finder::{catalog_years, CatalogCounts, CatalogYears};
use app_rules::freshness::{Key, KeyState};
use app_rules::school::subjects::SubjectIndex;
use app_rules::workspace::contracts::Offering;
use app_rules::workspace::dates::quarter_index;
use app_rules::workspace::records::string_field;

impl DataStore {
    #[cfg(any(test, feature = "test-support", feature = "demo"))]
    pub fn catalog_upsert_offerings(&self, offerings: &[Value]) -> Result<usize, DataError> {
        self.write(None, |transaction| {
            Self::catalog_upsert_offerings_in(transaction, offerings.iter().cloned())
        })
    }

    /// Merges offerings inside the caller's transaction, so an import commits
    /// its rows and its freshness together. One call takes a whole import:
    /// each call that changes a row reads the search index's row ids again.
    pub fn catalog_upsert_offerings_in(
        transaction: &Transaction<'_>,
        offerings: impl IntoIterator<Item = Value>,
    ) -> Result<usize, DataError> {
        let mut changed = 0;
        let mut fts_rowids = FtsRowIds::default();
        for offering in offerings {
            changed += usize::from(upsert_offering_in(transaction, offering, &mut fts_rowids)?);
        }
        Ok(changed)
    }

    /// The `dataset_state` rows of these keys, in order.
    pub fn catalog_key_states(&self, keys: &[Key]) -> Result<Vec<Option<KeyState>>, DataError> {
        let connection = self.open()?;
        keys.iter()
            .map(|key| crate::store::sync_state::get(&connection, key))
            .collect()
    }

    /// Which subject each code belongs to, merges followed
    /// (`d/ty6xqz`); empty until the registry is read.
    pub fn subject_index(&self) -> Result<SubjectIndex, DataError> {
        let mut connection = self.open()?;
        let snapshot = connection.transaction()?;
        subject_index_in(&snapshot)
    }

    /// The latest commit to the subject registry, for caches built from it.
    pub fn subject_version(&self) -> u64 {
        self.table_versions.latest(["subjects", "subject_codes"])
    }
}

/// The stored copy of each course file of a year: its index path, the hash
/// it was read at and how many offerings it had.
pub type KnownCourseFiles = std::collections::BTreeMap<String, (String, usize)>;

/// The stored copy of each course file of `year`.
pub fn known_course_files(
    connection: &Connection,
    year: i32,
) -> Result<KnownCourseFiles, DataError> {
    let mut statement =
        connection.prepare("SELECT source, hash, rows FROM catalog_files WHERE year=?1")?;
    let files = statement
        .query_map([year], |row| {
            Ok((
                row.get::<_, String>(0)?,
                (row.get::<_, String>(1)?, usize::try_from(row.get::<_, i64>(2)?).unwrap_or(0)),
            ))
        })?
        .collect::<Result<_, _>>()?;
    Ok(files)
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

/// `offering_id -> FTS rowids` for one catalog batch, read on its first use, so
/// updates delete by rowid instead of scanning the unindexed `offering_id`.
#[derive(Default)]
struct FtsRowIds(Option<HashMap<String, Vec<i64>>>);

impl FtsRowIds {
    fn load(
        &mut self,
        transaction: &Transaction<'_>,
    ) -> Result<&mut HashMap<String, Vec<i64>>, DataError> {
        match &mut self.0 {
            Some(map) => Ok(map),
            empty => {
                let mut map: HashMap<String, Vec<i64>> = HashMap::new();
                let mut statement =
                    transaction.prepare("SELECT rowid, offering_id FROM offerings_fts")?;
                let mut rows = statement.query([])?;
                while let Some(row) = rows.next()? {
                    map.entry(row.get(1)?).or_default().push(row.get(0)?);
                }
                Ok(empty.insert(map))
            }
        }
    }
}

/// Merges one offering into `offerings` and its search index.
fn upsert_offering_in(
    transaction: &Transaction<'_>,
    mut offering: Value,
    fts_rowids: &mut FtsRowIds,
) -> Result<bool, DataError> {
    let offering_id = string_field(&offering, "id")?.to_string();
    let existing: Option<String> = transaction
        .query_row("SELECT value FROM offerings WHERE id=?1", [&offering_id], |row| row.get(0))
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
    serde_json::from_value::<Offering>(offering.clone())
        .map_err(|error| format!("offering validation failed: {error}"))?;
    let changed = upsert_row(transaction, "offerings", &offering, true)?;
    index_offering(transaction, &offering, fts_rowids)?;
    Ok(changed || revived)
}

/// Replaces one offering's search index row.
fn index_offering(
    transaction: &Transaction<'_>,
    offering: &Value,
    fts_rowids: &mut FtsRowIds,
) -> Result<(), DataError> {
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
    let rowids = fts_rowids.load(transaction)?;
    if let Some(existing) = rowids.remove(id) {
        for rowid in existing {
            transaction
                .execute("DELETE FROM offerings_fts WHERE rowid=?1", [rowid])
                .map_err(DataError::from)?;
        }
    }
    transaction
        .execute(
            "INSERT INTO offerings_fts
                     (offering_id, code, title_ja, title_en, instructors_ja, instructors_en)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, code, title_ja, title_en, instructors_ja, instructors_en],
        )
        .map_err(DataError::from)?;
    rowids
        .entry(id.to_owned())
        .or_default()
        .push(transaction.last_insert_rowid());
    Ok(())
}

impl DataStore {
    #[cfg(feature = "agent")]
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

    /// The year whose stored syllabus each quarter of `year` is planned from.
    pub fn catalog_years(&self, year: u16) -> Result<CatalogYears, DataError> {
        catalog_years_in(&*self.open()?, year)
    }

    #[cfg(test)]
    pub(crate) fn catalog_offering(&self, id: &str) -> Result<Option<Value>, DataError> {
        let connection = self.open()?;
        catalog_offering_in(&connection, id)
    }
}

#[cfg(feature = "agent")]
/// Every live catalog row.
fn catalog_list(connection: &Connection) -> Result<Vec<Value>, DataError> {
    let mut statement = connection
        .prepare(
            "SELECT value FROM offerings
             WHERE deleted_at IS NULL AND missing_since IS NULL
             ORDER BY 1",
        )
        .map_err(DataError::from)?;
    let rows = statement
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(DataError::from)?
        .map(|row| {
            serde_json::from_str(&row.map_err(DataError::from)?)
                .map_err(|_| DataError::storage("catalog row contains invalid JSON"))
        })
        .collect();
    rows
}

/// How far back a quarter may borrow: the year before, or the one before that
/// while a year two ahead is planned.
const BORROWED_YEARS: u16 = 2;

/// `DataStore::subject_index`, read through `connection`.
pub(super) fn subject_index_in(connection: &Connection) -> Result<SubjectIndex, DataError> {
    let mut statement = connection.prepare("SELECT id, merged_into FROM subjects")?;
    let merged = statement
        .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut statement = connection.prepare("SELECT code, subject_id FROM subject_codes")?;
    let codes = statement
        .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(SubjectIndex::new(merged, codes))
}

pub(super) fn catalog_years_in(
    connection: &Connection,
    year: u16,
) -> Result<CatalogYears, DataError> {
    let mut statement = connection.prepare_cached(
        "SELECT o.year, q.value, COUNT(*)
         FROM offerings o, json_each(o.value,'$.quarters') q
         WHERE o.year BETWEEN ?1 AND ?2 AND o.deleted_at IS NULL AND o.missing_since IS NULL
           AND EXISTS (SELECT 1 FROM json_each(o.value,'$.schedule') s
                       WHERE json_extract(s.value,'$.kind')<>'tba')
         GROUP BY o.year, q.value",
    )?;
    let rows = statement
        .query_map([year.saturating_sub(BORROWED_YEARS), year], |row| {
            Ok((row.get(0)?, row.get::<_, String>(1)?, row.get(2)?))
        })?
        .collect::<Result<Vec<(u16, _, u16)>, _>>()?;
    let mut counts = CatalogCounts::new();
    for (own, quarter, timed) in rows {
        if let Some(index) = quarter_index(&quarter) {
            counts.entry(own).or_default()[index] = timed;
        }
    }
    Ok(catalog_years(year, &counts))
}

pub(super) fn catalog_offering_in(
    connection: &Connection,
    id: &str,
) -> Result<Option<Value>, DataError> {
    let raw: Option<String> = connection
        .query_row(
            "SELECT value FROM offerings
             WHERE id=?1 AND deleted_at IS NULL AND missing_since IS NULL",
            [id],
            |row| row.get(0),
        )
        .optional()
        .map_err(DataError::from)?;
    raw.map(|raw| {
        serde_json::from_str(&raw).map_err(|_| DataError::storage("offering contains invalid JSON"))
    })
    .transpose()
}
