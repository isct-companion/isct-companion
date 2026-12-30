//! One struct field, one SQLite column: a table is one [`record!`] list.
//!
//! Our own because no library fits: `serde_rusqlite` writes no nested value
//! and cannot read a `bool` of a flattened struct, and the derives for this
//! `rusqlite` know neither flattened structs nor JSON columns.
use rusqlite::types::{FromSql, ToSql, ToSqlOutput, Type, Value as Sql};
use rusqlite::{params_from_iter, Connection, Row};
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
    "INTEGER": bool, u8, u64;
    "REAL": f64;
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
    /// Empties the fields that have no column, as reading the row back does.
    fn clear_skipped(&mut self);
}

/// Columns with a table of their own, whose key is `id`.
pub(super) trait Record: Columns {
    const TABLE: &'static str;
    fn sql() -> &'static Statements;
}

/// SQL text is shared by every connection. Prepared statements still belong
/// to the connection that runs them.
pub(super) struct Statements {
    all: String,
    by_id: String,
    upsert: String,
    width: usize,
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

    pub(super) fn text<T: DeserializeOwned>(&mut self) -> rusqlite::Result<T> {
        let name = self.plain::<String>()?;
        serde_json::from_value(name.into()).map_err(|error| self.unreadable(error))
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
        serde_json::from_str(raw).map_err(|error| self.unreadable(error))
    }

    fn unreadable(&self, error: serde_json::Error) -> rusqlite::Error {
        rusqlite::Error::FromSqlConversionFailure(self.next - 1, Type::Text, error.into())
    }
}

pub(super) fn to_json<'a>(value: &impl Serialize) -> rusqlite::Result<ToSqlOutput<'a>> {
    let raw = serde_json::to_string(value)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
    Ok(ToSqlOutput::Owned(Sql::Text(raw)))
}

/// The name serde gives the variant of an enum without fields.
pub(super) fn to_text<'a>(value: &impl Serialize) -> rusqlite::Result<ToSqlOutput<'a>> {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(name)) => Ok(ToSqlOutput::Owned(Sql::Text(name))),
        Ok(_) => Err(rusqlite::Error::ToSqlConversionFailure("not a plain enum".into())),
        Err(error) => Err(rusqlite::Error::ToSqlConversionFailure(error.into())),
    }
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
/// nothing = SQLite's own type, `text` = an enum by its serde name, `json` =
/// JSON text, `json_or_null` = JSON text of an `Option`, `flatten` = the inner
/// struct's columns, `skip` = not stored.
/// A field left out, or listed twice, does not compile.
macro_rules! record {
    ($name:ident in $table:literal { $($list:tt)* }) => {
        $crate::store::record::record!($name { $($list)* });
        impl $crate::store::record::Record for $name {
            const TABLE: &'static str = $table;
            fn sql() -> &'static $crate::store::record::Statements {
                use $crate::store::record::Statements;
                static SQL: std::sync::LazyLock<Statements> =
                    std::sync::LazyLock::new(Statements::new::<$name>);
                &SQL
            }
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
            fn clear_skipped(&mut self) {
                let Self { $($field),* } = self;
                $($crate::store::record::record!(@clear $field $($how)?);)*
            }
        }
    };

    (@column $out:ident $field:ident) => {
        $out.push($crate::store::record::plain_column(
            stringify!($field),
            |record: &Self| &record.$field,
        ))
    };
    (@column $out:ident $field:ident text) => {
        $crate::store::record::record!(@column $out $field json)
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
    (@write $out:ident $field:ident text) => {
        $out.push($crate::store::record::to_text($field)?)
    };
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
    (@read $row:ident text) => { $row.text()? };
    (@read $row:ident json) => { $row.json()? };
    (@read $row:ident json_or_null) => { $row.json_or_null()? };
    (@read $row:ident flatten) => { $crate::store::record::Columns::read($row)? };
    (@read $row:ident skip) => { Default::default() };

    (@clear $field:ident skip) => { *$field = Default::default() };
    (@clear $field:ident flatten) => { $crate::store::record::Columns::clear_skipped($field) };
    (@clear $field:ident $($how:ident)?) => { let _ = $field; };
}
pub(super) use record;

pub(super) fn columns<R: Columns>() -> Vec<Column> {
    let mut columns = Vec::new();
    R::columns(&mut columns);
    columns
}

impl Statements {
    pub(super) fn new<R: Record>() -> Self {
        let columns = columns::<R>();
        let names: Vec<_> = columns.iter().map(|c| format!("\"{}\"", c.name)).collect();
        // Qualify names so SQLite cannot read a missing column as a string.
        let select = format!("SELECT t.{} FROM {} t", names.join(", t."), R::TABLE);
        let updates: Vec<_> = columns
            .iter()
            .filter(|column| column.name != "id")
            .map(|column| format!("\"{0}\"=excluded.\"{0}\"", column.name))
            .collect();
        let action = if updates.is_empty() {
            "NOTHING".to_owned()
        } else {
            format!("UPDATE SET {}", updates.join(", "))
        };
        let upsert = format!(
            "INSERT INTO {} ({}) VALUES ({}) ON CONFLICT(id) DO {action}",
            R::TABLE,
            names.join(", "),
            vec!["?"; names.len()].join(", "),
        );
        Self {
            all: format!("{select} ORDER BY t.id"),
            by_id: format!("{select} WHERE t.id=?1"),
            upsert,
            width: names.len(),
        }
    }
}

pub(super) fn select<R: Record>(
    connection: &Connection,
    id: Option<&str>,
) -> rusqlite::Result<Vec<R>> {
    let sql = R::sql();
    let mut statement =
        connection.prepare_cached(if id.is_some() { &sql.by_id } else { &sql.all })?;
    let rows =
        statement.query_map(params_from_iter(id), |row| R::read(&mut Reader { row, next: 0 }))?;
    rows.collect()
}

pub(super) fn upsert<R: Record>(connection: &Connection, record: &R) -> rusqlite::Result<()> {
    let sql = R::sql();
    let mut values = Vec::with_capacity(sql.width);
    record.write(&mut values)?;
    connection
        .prepare_cached(&sql.upsert)?
        .execute(params_from_iter(values))?;
    Ok(())
}
