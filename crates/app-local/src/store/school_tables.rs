//! The tables of what the school lists, whose columns are their struct's
//! fields, and which freshness keys write each.
use super::record::{record, upsert, Column, Columns, Reader, Record};
use super::tables::{from_row, table, Table};
use super::*;
use app_rules::freshness::Dataset;
use app_rules::workspace::contracts::GpaSummary;
use app_rules::workspace::school_records::{
    GpaByTerm, Grade, Registration, RegistrationState, RequirementProgress, SchoolOrigin,
};
use rusqlite::types::ToSqlOutput;
use serde::{de::DeserializeOwned, Deserialize, Serialize};

/// A record a read of the school found, and the hash of what it said then, by
/// which the next read knows that nothing changed (`versioned::put_read_row`).
#[derive(Deserialize, Serialize)]
#[serde(transparent)]
pub(crate) struct ReadRow<R> {
    pub record: R,
    #[serde(skip)]
    pub hash: String,
}

impl<R: Columns> Columns for ReadRow<R> {
    fn columns(out: &mut Vec<Column>) {
        R::columns(out);
        out.push(Column {
            name: "hash",
            sql_type: "TEXT",
            nullable: false,
        });
    }

    fn write<'a>(&'a self, out: &mut Vec<ToSqlOutput<'a>>) -> rusqlite::Result<()> {
        self.record.write(out)?;
        out.push(self.hash.as_str().into());
        Ok(())
    }

    fn read(row: &mut Reader<'_, '_>) -> rusqlite::Result<Self> {
        Ok(Self {
            record: R::read(row)?,
            hash: row.plain()?,
        })
    }

    fn clear_skipped(&mut self) {
        self.record.clear_skipped();
    }
}

/// Lists the fields of a record a read writes, as `record!` does.
macro_rules! read_record {
    ($name:ident in $table:literal { $($list:tt)* }) => {
        record!($name { $($list)* });
        record!(@table ReadRow<$name>, $table, "id");
    };
}

record!(SchoolOrigin {
    source: json_or_null,
    source_key,
    last_seen_at,
    missing_since,
});

read_record!(Registration in "registrations" {
    meta: flatten,
    origin: flatten,
    offering_id,
    kind,
    code,
    title,
    instructor,
    schedule: json_or_null,
    requirement: json_or_null,
    course_state,
    declared_only,
    credits: json_or_null,
    unit,
    unit_total,
    quarters: json_or_null,
    effective_credits,
    inactive_quarters: json_or_null,
});

read_record!(RegistrationState in "registration_states" {
    meta: flatten,
    origin: flatten,
    state,
    raw,
    saved_at,
});

read_record!(Grade in "grades" {
    meta: flatten,
    origin: flatten,
    category: json,
    title,
    code,
    instructor,
    recommended,
    credits,
    effective_credits,
    result,
    quarter,
    completed,
});

read_record!(RequirementProgress in "requirement_progress" {
    meta: flatten,
    origin: flatten,
    table,
    category,
    label,
    value,
});

read_record!(GpaSummary in "gpa_summary" {
    meta: flatten,
    scope,
    gpa,
    gpt,
    earned_credits,
    pass_rate,
    fetched_at,
    source: json_or_null,
    source_key,
    last_seen_at,
    missing_since,
});

read_record!(GpaByTerm in "gpa_by_term" {
    meta: flatten,
    origin: flatten,
    cells: json,
});

/// A school table, and what an upgrade needs to know of it.
pub(super) struct SchoolTable {
    pub table: Table,
    /// The keys whose reads write it: a dataset, and what its key starts with.
    pub read_by: &'static [(Dataset, &'static str)],
    /// Stores a row an older format kept as JSON, under the hash it had.
    pub convert: fn(&Transaction<'_>, &Value, String) -> Result<(), DataError>,
}

pub(super) const SCHOOL_TABLES: &[SchoolTable] = &[
    read_table::<Registration>(&[
        (Dataset::KyomuPage, "registrations"),
        (Dataset::KyomuPage, "declared"),
    ]),
    read_table::<RegistrationState>(&[(Dataset::KyomuPage, "registrations")]),
    read_table::<Grade>(&[(Dataset::KyomuPage, "grades")]),
    read_table::<RequirementProgress>(&[(Dataset::KyomuPage, "requirements")]),
    read_table::<GpaSummary>(&[(Dataset::KyomuPage, "gpa")]),
    read_table::<GpaByTerm>(&[(Dataset::KyomuPage, "gpa")]),
];

const fn read_table<R>(read_by: &'static [(Dataset, &'static str)]) -> SchoolTable
where
    R: Serialize + DeserializeOwned,
    ReadRow<R>: Record,
{
    SchoolTable {
        table: table::<ReadRow<R>, true>(),
        read_by,
        convert: |transaction, row, hash| {
            let mut read = from_row::<ReadRow<R>>(row)?;
            read.hash = hash;
            Ok(upsert(transaction, &read)?)
        },
    }
}

#[cfg(test)]
#[path = "../tests/data__school_tables.rs"]
mod tests;
