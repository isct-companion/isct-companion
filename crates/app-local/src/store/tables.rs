//! The JSON rows that callers which are not typed yet take of a table whose
//! columns are its struct's fields.
use super::record::{select, upsert, Record};
use super::*;
use app_rules::workspace::versions::canonical_numbers;
use rusqlite::types::ToSql;
use serde::{de::DeserializeOwned, Serialize};

/// Reads the rows of a table, as `t`, that the rest of the statement picks and
/// orders.
type ReadRows = fn(&Connection, &str, &[&dyn ToSql]) -> Result<Vec<Value>, DataError>;

/// What callers that hold a table's name and JSON rows do with its struct.
pub(super) struct Table {
    pub name: &'static str,
    #[cfg(test)]
    pub columns: fn() -> Vec<super::record::Column>,
    pub rows: ReadRows,
    /// A row as [`Self::rows`] would give it back, without the fields this
    /// version does not know or store.
    pub known: fn(&Value) -> Result<Value, DataError>,
    pub save: fn(&Transaction<'_>, &Value) -> Result<(), DataError>,
}

/// The table of `R`. Its rows leave a field without a value out, or keep it as
/// the `null` its struct writes when `NULLS`.
pub(super) const fn table<R, const NULLS: bool>() -> Table
where
    R: Record + Serialize + DeserializeOwned,
{
    Table {
        name: R::TABLE,
        #[cfg(test)]
        columns: super::record::columns::<R>,
        rows: |connection, rest, params| {
            let found = select::<R>(connection, rest, params)?;
            found.iter().map(to_row::<R, NULLS>).collect()
        },
        known: |row| to_row::<R, NULLS>(&from_row::<R>(row)?),
        save: |transaction, row| Ok(upsert(transaction, &from_row::<R>(row)?)?),
    }
}

pub(super) fn find(table: &str) -> Result<&'static Table, DataError> {
    let school = school_tables::SCHOOL_TABLES
        .iter()
        .map(|known| &known.table);
    user_tables::USER_TABLES
        .iter()
        .chain(user_tables::DEVICE_TABLES)
        .chain(school)
        .find(|known| known.name == table)
        .ok_or_else(|| DataError::storage(format!("{table} is not a table of records")))
}

pub(super) fn from_row<R: Record + DeserializeOwned>(row: &Value) -> Result<R, DataError> {
    let mut record =
        R::deserialize(row).map_err(|error| format!("{} validation failed: {error}", R::TABLE))?;
    record.clear_skipped();
    Ok(record)
}

pub(super) fn to_row<R: Serialize, const NULLS: bool>(record: &R) -> Result<Value, DataError> {
    let mut row = serde_json::to_value(record)?;
    if !NULLS {
        normalize_optional_nulls(&mut row);
    }
    // Rows hold 2, not 2.0: two versions of one are compared.
    canonical_numbers(&mut row);
    Ok(row)
}

#[cfg(test)]
#[path = "../tests/data__tables.rs"]
mod tests;
