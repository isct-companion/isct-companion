//! The version before the person's document, as far as a conversion of what
//! it kept can tell: a readable copy whose records say when each of their
//! fields was last written. Two of its copies merged into the later write of
//! every field. Remove with app-rules' merge/old_copy.rs.
use super::{Value, WorkspaceService};
use app_rules::merge::document::{records_at, DELETED, SETTINGS};
use app_rules::merge::local_edit;
use app_rules::merge::old_copy::convert;
use app_rules::merge::units::split;
use app_rules::workspace::backup::{backup_document, USER_BACKUP_TABLES};
use app_rules::workspace::fields::{Stamp, HISTORY, LEGACY_ID};
use automerge::AutoCommit;
use serde_json::{json, Map};
use std::collections::BTreeSet;

/// What `device` would hold on that version.
pub(super) fn copy_of(device: &WorkspaceService) -> Value {
    let doc = device.store.user_document().unwrap();
    let at = device.store.export_document().unwrap()["exportedAt"].clone();
    written_out(doc, at)
}

pub(super) fn merge(a: &Value, b: &Value) -> Value {
    let mut doc = convert(a).unwrap();
    doc.merge(&mut convert(b).unwrap()).unwrap();
    written_out(doc, a["exportedAt"].clone())
}

/// An edit of the row `prior` into `row`, on `device` at `at`. Returns
/// whether it changed anything.
pub(super) fn edit(table: &str, prior: &Value, row: &mut Value, at: &str, device: &str) -> bool {
    let changed = local_edit::changes(&split(table, prior), split(table, row), &BTreeSet::new());
    let deleted = prior[DELETED] != row[DELETED];
    if changed.is_empty() && !deleted {
        return false;
    }
    let history = &mut row[HISTORY];
    let stamps = history["fields"].as_object().unwrap().values();
    let stamps = stamps.chain([&history["deletion"]["at"]]);
    let latest = stamps.filter_map(|at| at[0].as_i64()).max().unwrap_or(0);
    let now = chrono::DateTime::parse_from_rfc3339(at).unwrap();
    let stamp = Stamp(now.timestamp_millis().max(latest + 1), 0, device.to_owned());
    for unit in changed.into_keys() {
        history["fields"][unit] = json!(stamp);
    }
    if deleted {
        row[HISTORY]["deletion"] = json!({"at": stamp, "deleted": row[DELETED]});
    }
    let rev = row["rev"].as_u64().unwrap() + 1;
    row["rev"] = json!(rev);
    row[HISTORY]["rev"] = json!(rev);
    row["updatedAt"] = json!(at);
    row["updatedBy"] = json!(device);
    true
}

fn written_out(mut doc: AutoCommit, at: Value) -> Value {
    let mut tables = Map::new();
    for table in USER_BACKUP_TABLES.iter().chain([&SETTINGS]) {
        tables.insert((*table).to_owned(), json!([]));
    }
    for (table, rows) in &mut tables {
        let rows = rows.as_array_mut().unwrap();
        for (id, record) in records_at(&mut doc, table, app_infra::clock::now()).unwrap() {
            let setting = table == SETTINGS;
            let mut row = record.row(if setting { &id } else { table });
            row.insert(if setting { "key" } else { "id" }.into(), json!(id));
            row.insert("rev".into(), json!(1));
            let mut history = record.history(1);
            // It gave these rows ids of their own.
            if matches!(table.as_str(), "schedule_overrides" | "course_overrides") {
                let made = json!(format!("made {id}"));
                let own = row.remove(LEGACY_ID).unwrap_or(made);
                row.insert("id".into(), own);
                history["fields"].as_object_mut().unwrap().remove(LEGACY_ID);
            }
            row.insert(HISTORY.into(), history);
            rows.push(Value::Object(row));
        }
    }
    let mut copy = backup_document(at, Value::Object(tables));
    copy["schemaVersion"] = json!(10);
    copy
}
