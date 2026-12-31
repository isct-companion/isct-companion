use super::record::{select, upsert};
use super::tables::{from_row, to_row};
use super::*;
use app_rules::freshness::{Key, KeyState};
use app_rules::school::subjects::SubjectIndex;
use app_rules::text::locale::Localized;
use app_rules::workspace::contracts::Offering;
use rusqlite::types::ToSql;
use std::cmp::Ordering;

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
        let mut statement = snapshot.prepare("SELECT id, merged_into FROM subjects")?;
        let merged = statement
            .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        let mut statement = snapshot.prepare("SELECT code, subject_id FROM subject_codes")?;
        let codes = statement
            .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(SubjectIndex::new(merged, codes))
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

fn same_content(incoming: &Offering, stored: &Offering) -> Result<bool, DataError> {
    let content = |offering: &Offering| {
        let mut row = to_row::<_, true>(offering)?;
        if let Some(object) = row.as_object_mut() {
            for field in ROW_METADATA {
                object.remove(field);
            }
        }
        Ok::<_, DataError>(row)
    };
    Ok(content(incoming)? == content(stored)?)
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

/// Merges one offering into `offerings` and its search index. A source that
/// lists a row again brings it back from missing; a row whose content did not
/// change is not written.
fn upsert_offering_in(
    transaction: &Transaction<'_>,
    mut offering: Value,
    fts_rowids: &mut FtsRowIds,
) -> Result<bool, DataError> {
    let timestamp = now();
    let object = offering
        .as_object_mut()
        .ok_or_else(|| "offering must be an object".to_string())?;
    object.entry("rev").or_insert(Value::from(1));
    for (field, value) in [
        ("updatedAt", timestamp.as_str()),
        ("updatedBy", "catalog"),
        ("lastSeenAt", timestamp.as_str()),
    ] {
        object.entry(field).or_insert_with(|| value.into());
    }
    let offering: Offering = from_row(&offering)?;
    let stored = select::<Offering>(transaction, "WHERE t.id=?1", [&offering.meta.id])?.pop();
    if let Some(stored) = stored {
        if same_content(&offering, &stored)? {
            return Ok(false);
        }
    }
    upsert(transaction, &offering)?;
    index_offering(transaction, &offering, fts_rowids)?;
    Ok(true)
}

/// Replaces one offering's search index row.
fn index_offering(
    transaction: &Transaction<'_>,
    offering: &Offering,
    fts_rowids: &mut FtsRowIds,
) -> Result<(), DataError> {
    let id = &offering.meta.id;
    let names = |language: fn(&Localized) -> &Option<String>| {
        let names = offering
            .instructors
            .iter()
            .filter_map(|name| language(name).as_deref());
        names.collect::<Vec<_>>().join(" ")
    };
    let title = &offering.title;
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
            params![
                id,
                offering.code,
                title.ja.as_deref().unwrap_or_default(),
                title.en.as_deref().unwrap_or_default(),
                names(|name| &name.ja),
                names(|name| &name.en),
            ],
        )
        .map_err(DataError::from)?;
    rowids
        .entry(id.to_owned())
        .or_default()
        .push(transaction.last_insert_rowid());
    Ok(())
}

/// The offerings, as `t`, that the rest of the statement picks and orders.
pub(super) fn offerings(
    connection: &Connection,
    rest: &str,
    params: &[&dyn ToSql],
) -> Result<Vec<Value>, DataError> {
    let found = select::<Offering>(connection, rest, params)?;
    found.iter().map(to_row::<_, true>).collect()
}

/// The live offerings the condition picks, as the catalog is listed.
fn listed(
    connection: &Connection,
    condition: &str,
    params: &[&dyn ToSql],
) -> Result<Vec<Value>, DataError> {
    let live = format!("WHERE t.deleted_at IS NULL AND t.missing_since IS NULL {condition}");
    let mut found = select::<Offering>(connection, &live, params)?;
    found.sort_by(in_list_order);
    found.iter().map(to_row::<_, true>).collect()
}

/// The order the catalog is listed in, which the finder keeps for courses of
/// one code: by course file, the courses given in classes first, then what
/// tells two of them apart. It is the order of the JSON text the rows once
/// were, so a name ends in the quote it had there: `1 再履修` is before `1`.
fn in_list_order(a: &Offering, b: &Offering) -> Ordering {
    let name = |a: &str, b: &str| a.bytes().chain(*b"\"").cmp(b.bytes().chain(*b"\""));
    let optional = |a: &Option<String>, b: &Option<String>| match (a, b) {
        (Some(a), Some(b)) => name(a, b),
        _ => a.is_none().cmp(&b.is_none()),
    };
    let credits = |offering: &Offering| {
        let split = &offering.credits;
        [split.exercise, split.lab, split.lecture]
    };
    optional(&a.catalog_file, &b.catalog_file)
        .then_with(|| optional(&a.class, &b.class))
        .then_with(|| name(&a.code, &b.code))
        .then_with(|| {
            credits(a)
                .partial_cmp(&credits(b))
                .unwrap_or(Ordering::Equal)
        })
        .then_with(|| optional(&a.format.delivery, &b.format.delivery))
        .then_with(|| a.format.kinds.cmp(&b.format.kinds))
        .then_with(|| a.meta.id.cmp(&b.meta.id))
}

impl DataStore {
    #[cfg(feature = "agent")]
    pub fn catalog_search(&self, query: &str) -> Result<Vec<Value>, DataError> {
        let connection = self.open()?;
        if query.trim().is_empty() {
            return listed(&connection, "", &[]);
        }
        let expression = query
            .split_whitespace()
            .map(|token| format!("\"{}\"", token.replace('"', "\"\"")))
            .map(|token| format!("{token}*"))
            .collect::<Vec<_>>()
            .join(" ");
        offerings(
            &connection,
            "JOIN offerings_fts f ON f.offering_id=t.id
             WHERE t.deleted_at IS NULL AND t.missing_since IS NULL AND offerings_fts MATCH ?1
             ORDER BY f.rank LIMIT 100",
            &[&expression],
        )
    }

    /// The live offerings of one academic year through `offerings_by_year`.
    pub fn catalog_year(&self, year: u16) -> Result<Vec<Value>, DataError> {
        listed(&*self.open()?, "AND t.year=?1", &[&year])
    }

    pub(crate) fn catalog_offering(&self, id: &str) -> Result<Option<Value>, DataError> {
        let connection = self.open()?;
        catalog_offering_in(&connection, id)
    }
}

pub(super) fn catalog_offering_in(
    connection: &Connection,
    id: &str,
) -> Result<Option<Value>, DataError> {
    let live = "WHERE t.id=?1 AND t.deleted_at IS NULL AND t.missing_since IS NULL";
    Ok(offerings(connection, live, &[&id])?.pop())
}
