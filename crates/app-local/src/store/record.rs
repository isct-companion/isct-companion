//! One struct field, one SQLite column: a table is one [`record!`] list.
//!
//! Our own because no library fits: `serde_rusqlite` writes no nested value
//! and cannot read a `bool` of a flattened struct, and the derives for this
//! `rusqlite` know neither flattened structs nor JSON columns.
use rusqlite::types::{FromSql, ToSql, ToSqlOutput, Type, Value as Sql};
use rusqlite::{params_from_iter, Connection, Params, Row};
use serde::{de::DeserializeOwned, Serialize};

/// A column as `CREATE TABLE` must declare it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Column {
    pub name: &'static str,
    pub sql_type: &'static str,
    pub nullable: bool,
}

/// A field type SQLite holds as it is.
pub(super) trait Plain: FromSql + ToSql {
    const TYPE: &'static str;
    const NULLABLE: bool = false;
}

macro_rules! plain {
    ($($sql:literal: $($name:ty),+;)+) => {
        $($(impl Plain for $name { const TYPE: &'static str = $sql; })+)+
    };
}
plain! {
    "TEXT": String;
    "INTEGER": u64;
}

impl<T: Plain> Plain for Option<T> {
    const TYPE: &'static str = T::TYPE;
    const NULLABLE: bool = true;
}

/// A struct whose fields are columns.
pub(super) trait Columns: Sized {
    fn columns(out: &mut Vec<Column>);
    fn write<'a>(&'a self, out: &mut Vec<ToSqlOutput<'a>>) -> rusqlite::Result<()>;
    fn read(row: &mut Reader<'_, '_>) -> rusqlite::Result<Self>;
}

/// Columns with a table of their own, whose key is `id`.
pub(super) trait Record: Columns {
    const TABLE: &'static str;
}

/// Reads a row's columns in the order [`Columns::columns`] lists them.
pub(super) struct Reader<'r, 's> {
    row: &'r Row<'s>,
    next: usize,
}

impl Reader<'_, '_> {
    pub(super) fn plain<T: Plain>(&mut self) -> rusqlite::Result<T> {
        let column = self.next;
        self.next += 1;
        self.row.get(column)
    }

    pub(super) fn json<T: DeserializeOwned>(&mut self) -> rusqlite::Result<T> {
        let raw = self.plain::<String>()?;
        self.parsed(&raw)
    }

    pub(super) fn json_or_null<T: DeserializeOwned>(&mut self) -> rusqlite::Result<Option<T>> {
        let raw = self.plain::<Option<String>>()?;
        raw.map(|raw| self.parsed(&raw)).transpose()
    }

    fn parsed<T: DeserializeOwned>(&self, raw: &str) -> rusqlite::Result<T> {
        serde_json::from_str(raw).map_err(|error| {
            let column = self.next - 1;
            rusqlite::Error::FromSqlConversionFailure(column, Type::Text, error.into())
        })
    }
}

pub(super) fn to_json<'a>(value: &impl Serialize) -> rusqlite::Result<ToSqlOutput<'a>> {
    let raw = serde_json::to_string(value)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
    Ok(ToSqlOutput::Owned(Sql::Text(raw)))
}

/// The column of a plain field, whose type the field itself gives.
pub(super) fn plain_column<S, F: Plain>(name: &'static str, _: fn(&S) -> &F) -> Column {
    Column {
        name,
        sql_type: F::TYPE,
        nullable: F::NULLABLE,
    }
}

/// The columns of a flattened field, whose type the field itself gives.
pub(super) fn flattened<S, F: Columns>(_: fn(&S) -> &F, out: &mut Vec<Column>) {
    F::columns(out);
}

/// Lists a struct's fields as the columns of `table`. After a field:
/// nothing = SQLite's own type, `json` = JSON text, `json_or_null` = JSON text
/// of an `Option`, `flatten` = the inner struct's columns, `skip` = not stored.
/// A field left out, or listed twice, does not compile.
macro_rules! record {
    ($name:ident in $table:literal { $($list:tt)* }) => {
        $crate::store::record::record!($name { $($list)* });
        impl $crate::store::record::Record for $name {
            const TABLE: &'static str = $table;
        }
    };
    ($name:ident { $($field:ident $(: $how:ident)?),* $(,)? }) => {
        impl $crate::store::record::Columns for $name {
            fn columns(out: &mut Vec<$crate::store::record::Column>) {
                $($crate::store::record::record!(@column out $field $($how)?);)*
            }
            fn write<'a>(
                &'a self,
                out: &mut Vec<rusqlite::types::ToSqlOutput<'a>>,
            ) -> rusqlite::Result<()> {
                let Self { $($field),* } = self;
                $($crate::store::record::record!(@write out $field $($how)?);)*
                Ok(())
            }
            fn read(row: &mut $crate::store::record::Reader<'_, '_>) -> rusqlite::Result<Self> {
                Ok(Self { $($field: $crate::store::record::record!(@read row $($how)?)),* })
            }
        }
    };

    (@column $out:ident $field:ident) => {
        $out.push($crate::store::record::plain_column(
            stringify!($field),
            |record: &Self| &record.$field,
        ))
    };
    (@column $out:ident $field:ident json) => {
        $out.push($crate::store::record::Column {
            name: stringify!($field), sql_type: "TEXT", nullable: false,
        })
    };
    (@column $out:ident $field:ident json_or_null) => {
        $out.push($crate::store::record::Column {
            name: stringify!($field), sql_type: "TEXT", nullable: true,
        })
    };
    (@column $out:ident $field:ident flatten) => {
        $crate::store::record::flattened(|record: &Self| &record.$field, $out)
    };
    (@column $out:ident $field:ident skip) => {};

    (@write $out:ident $field:ident) => { $out.push(rusqlite::ToSql::to_sql($field)?) };
    (@write $out:ident $field:ident json) => {
        $out.push($crate::store::record::to_json($field)?)
    };
    (@write $out:ident $field:ident json_or_null) => {
        $out.push(match $field {
            Some(value) => $crate::store::record::to_json(value)?,
            None => rusqlite::types::ToSqlOutput::Owned(rusqlite::types::Value::Null),
        })
    };
    (@write $out:ident $field:ident flatten) => {
        $crate::store::record::Columns::write($field, $out)?
    };
    (@write $out:ident $field:ident skip) => { let _ = $field; };

    (@read $row:ident) => { $row.plain()? };
    (@read $row:ident json) => { $row.json()? };
    (@read $row:ident json_or_null) => { $row.json_or_null()? };
    (@read $row:ident flatten) => { $crate::store::record::Columns::read($row)? };
    (@read $row:ident skip) => { Default::default() };
}
pub(super) use record;

pub(super) fn columns<R: Columns>() -> Vec<Column> {
    let mut columns = Vec::new();
    R::columns(&mut columns);
    columns
}

/// `t."name"`: quoted for columns named like SQL words (`from`), and with the
/// table because SQLite reads an unknown "name" alone as a string.
fn select_sql<R: Record>(rest: &str) -> String {
    let names: Vec<_> = columns::<R>()
        .iter()
        .map(|column| format!("t.\"{}\"", column.name))
        .collect();
    format!("SELECT {} FROM {} t {rest}", names.join(", "), R::TABLE)
}

fn upsert_sql<R: Record>() -> String {
    let columns = columns::<R>();
    let list = |each: fn(&Column) -> String| {
        let parts: Vec<_> = columns.iter().map(each).collect();
        parts.join(", ")
    };
    format!(
        "INSERT INTO {} ({}) VALUES ({}) ON CONFLICT(id) DO UPDATE SET {}",
        R::TABLE,
        list(|column| format!("\"{}\"", column.name)),
        list(|_| "?".into()),
        list(|column| format!("\"{0}\"=excluded.\"{0}\"", column.name)),
    )
}

/// The rows `rest` (`WHERE …`, `ORDER BY …`) picks of `R`'s table, named `t`.
pub(super) fn select<R: Record>(
    connection: &Connection,
    rest: &str,
    params: impl Params,
) -> rusqlite::Result<Vec<R>> {
    let mut statement = connection.prepare_cached(&select_sql::<R>(rest))?;
    let rows = statement.query_map(params, |row| R::read(&mut Reader { row, next: 0 }))?;
    rows.collect()
}

pub(super) fn upsert<R: Record>(connection: &Connection, record: &R) -> rusqlite::Result<()> {
    let mut values = Vec::new();
    record.write(&mut values)?;
    connection
        .prepare_cached(&upsert_sql::<R>())?
        .execute(params_from_iter(values))?;
    Ok(())
}
