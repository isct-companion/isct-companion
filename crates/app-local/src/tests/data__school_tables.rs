use super::*;
use crate::store::versioned::{put_read_row, Origin};
use crate::test_support::{completed, data, key_state, row};
use app_rules::freshness::Key;

/// A row of each table as the reader of its page or file gives it, every field
/// and every `null` in it, with what the store adds.
fn samples() -> Vec<(&'static str, Value)> {
    let kyomu = |table: &str, id: &str, fields: Value| {
        let mut row = json!({"id":id,"rev":3,"updatedAt":"2026-10-02T00:00:00+00:00",
            "updatedBy":"kyomu","source":{"provider":"kyomu"},
            "sourceKey":format!("kyomu:default:{table}:{id}"),
            "lastSeenAt":"2026-10-02T00:00:00+00:00"});
        let object = row.as_object_mut().unwrap();
        object.extend(fields.as_object().unwrap().clone());
        row
    };
    vec![
        (
            "registrations",
            kyomu(
                "registrations",
                "kyomu-registration:202602440",
                json!({"offeringId":"202602440","title":"計算","code":"CSC.T251-1",
                    "instructor":"佐藤","schedule":[
                        {"quarter":"3Q","day":"月","periods":[3,4],"room":"W9-101"},
                        {"raw":"集中講義等"}],
                    "requirement":{"category":"A","mark":"required"},"courseState":"declared",
                    "declaredOnly":false,"credits":{"lecture":1,"exercise":0.5,"lab":0},
                    "inactiveQuarters":["3Q"]}),
            ),
        ),
        (
            "registrations",
            kyomu(
                "registrations",
                "kyomu-declared:202602431",
                json!({"offeringId":"202602431","kind":"declared","unit":"u1","unitTotal":14.5,
                    "code":"CSC.T273","title":"計算","quarters":[3,4],
                    "requirement":{"raw":"選択"},"credits":{"lecture":2,"exercise":0,"lab":0},
                    "effectiveCredits":2}),
            ),
        ),
        (
            "registration_states",
            kyomu(
                "registration_states",
                "kyomu-registration-state",
                json!({"state":"saved","raw":"一時保存","savedAt":null}),
            ),
        ),
        (
            "grades",
            kyomu(
                "grades",
                "kyomu-grade:CSC.T241:2025-4Q:0",
                json!({"category":{"ja":"専門科目"},"title":"計算","code":"CSC.T241",
                    "recommended":"A","credits":"[1-1-0]","effectiveCredits":1.5,"result":"90",
                    "quarter":"3-4Q","completed":"2025-4Q"}),
            ),
        ),
        (
            "grades",
            kyomu(
                "grades",
                "kyomu-grade:flat:1",
                json!({"category":{"ja":"大学院科目"},"title":"特別演習","instructor":"佐藤",
                    "credits":"2","result":"合格","completed":"2025-2Q"}),
            ),
        ),
        (
            "requirement_progress",
            kyomu(
                "requirement_progress",
                "kyomu-requirement:0:1:専門:修得済",
                json!({"table":0,"category":"専門","label":"修得済","value":"24"}),
            ),
        ),
        (
            "gpa_summary",
            kyomu(
                "gpa_summary",
                "kyomu-gpa:all",
                json!({"scope":"all","gpa":3.25,"gpt":130,"earnedCredits":40,"passRate":98.5,
                    "fetchedAt":"2026-10-02T00:00:00+00:00"}),
            ),
        ),
        (
            "gpa_by_term",
            kyomu("gpa_by_term", "kyomu-gpa-term:0", json!({"cells":["2025","1Q","3.2"]})),
        ),
    ]
}

/// Gives every school table with columns the form school format 17/18 and older
/// had, the whole row as JSON in `value`, and `store`'s file that format:
/// opening it again upgrades it.
fn with_json_school_rows(store: &DataStore) {
    let connection = store.test_connection();
    for table in SCHOOL_TABLES.iter().map(|known| known.table.name) {
        let rows = read_rows(&connection, table).unwrap();
        connection
            .execute_batch(&format!(
                "DROP TABLE {table};
                 CREATE TABLE {table} (
                   id TEXT PRIMARY KEY, value TEXT NOT NULL, hash TEXT NOT NULL,
                   updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, rev INTEGER NOT NULL,
                   source TEXT, deleted_at TEXT, last_seen_at TEXT, missing_since TEXT
                 );
                 CREATE INDEX {table}_by_rev ON {table}(rev);"
            ))
            .unwrap();
        for row in rows {
            connection
                .execute(
                    &format!("INSERT INTO {table} VALUES (?1,?2,'stored',?3,?4,?5,NULL,?6,?7,?8)"),
                    params![
                        row["id"].as_str(),
                        row.to_string(),
                        row["updatedAt"].as_str(),
                        row["updatedBy"].as_str(),
                        row["rev"].as_i64(),
                        row["deletedAt"].as_str(),
                        row["lastSeenAt"].as_str(),
                        row["missingSince"].as_str(),
                    ],
                )
                .unwrap();
        }
    }
    let version: i64 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    connection
        .pragma_update(None, "user_version", version - 2)
        .unwrap();
}

/// A field a reader gives and the struct lacks would be gone from every view,
/// and a `null` left out, or the other way round, is another content hash.
#[test]
fn a_school_row_reads_back_as_its_reader_gave_it() {
    let store = data("school-fields");
    for (table, sample) in samples() {
        store
            .write::<_, DataError>(None, |tx| upsert_row(tx, table, &sample, true))
            .unwrap();
        let rows = read_rows(&store.test_connection(), table).unwrap();
        assert_eq!(row(&rows, sample["id"].as_str().unwrap()), &sample, "{table}");
    }
    let covered: BTreeSet<_> = samples().into_iter().map(|(table, _)| table).collect();
    let known: BTreeSet<_> = SCHOOL_TABLES.iter().map(|known| known.table.name).collect();
    assert_eq!(covered, known);
}

/// An older store's JSON rows are all there after their tables get columns, a
/// row the school no longer lists stays missing, and a read that finds what
/// was stored before writes nothing. A row that cannot be read is left out, and
/// only what it came from is read again.
#[test]
fn an_older_store_keeps_its_school_rows_when_their_tables_get_columns() {
    let store = data("school-upgrade");
    let directory = store.directory().to_owned();
    let gone = "2026-10-05T00:00:00Z";
    let mut kept = samples();
    for (index, field) in [(0, "missingSince"), (3, "missingSince"), (4, "deletedAt")] {
        kept[index].1[field] = json!(gone);
    }
    let gpa = Key::new(Dataset::KyomuPage, "gpa");
    let grades = Key::new(Dataset::KyomuPage, "grades");
    store
        .write::<_, DataError>(None, |tx| {
            for (table, sample) in &kept {
                upsert_row(tx, table, sample, true)?;
            }
            for key in [&gpa, &grades] {
                completed(tx, key, Some("v"), app_infra::clock::now())?;
            }
            Ok(())
        })
        .unwrap();
    with_json_school_rows(&store);
    store
        .test_connection()
        .execute_batch(
            "INSERT INTO gpa_by_term(id,value,hash,updated_at,updated_by,rev)
               VALUES('no-cells','{\"id\":\"no-cells\"}','h','','kyomu',1),
                     ('no-json','{','h','','kyomu',1);",
        )
        .unwrap();
    drop(store);

    let store = DataStore::initialize_dir(directory).unwrap().0;
    let connection = store.test_connection();
    for (table, sample) in &kept {
        let rows = read_rows(&connection, table).unwrap();
        assert_eq!(row(&rows, sample["id"].as_str().unwrap()), sample, "{table}");
    }
    assert_eq!(read_rows(&connection, "gpa_by_term").unwrap().len(), 1);
    let due = |key: &Key| !key_state(&store, key).unwrap().due_marks.is_empty();
    assert!(due(&gpa) && !due(&grades));
    let hashes: i64 = connection
        .query_row("SELECT count(*) FROM grades WHERE hash='stored'", [], |row| row.get(0))
        .unwrap();
    assert_eq!(hashes, 2);
}

/// A read writes a row when its content changed or it had gone, and nothing
/// when the row says what it said before, however the store has it.
#[test]
fn a_read_writes_only_what_it_found_new() {
    let store = data("school-reads");
    let grade = json!({"id":"g","category":{"ja":"専門科目"},"title":"計算","result":"90",
        "effectiveCredits":2.0});
    let read = |row: &Value| {
        store
            .write::<_, DataError>(None, |tx| put_read_row::<Grade>(tx, row.clone(), Origin::Kyomu))
            .unwrap()
    };
    let stored = || {
        read_rows(&store.test_connection(), "grades")
            .unwrap()
            .remove(0)
    };
    assert!(read(&grade));
    let first = stored();
    assert_eq!((&first["rev"], &first["effectiveCredits"]), (&json!(1), &json!(2)));
    assert_eq!(first["sourceKey"], "kyomu:default:grades:g");
    assert!(!read(&grade));
    assert_eq!(stored(), first);

    let marked = store
        .write::<_, DataError>(None, |tx| {
            let missing = || "2026-10-05T00:00:00Z";
            let live = Default::default();
            Ok(versioned::mark_missing_rows(tx, "grades", vec!["g".into()], &live, missing)?)
        })
        .unwrap();
    assert_eq!(marked, 1);
    assert_eq!(
        (&stored()["rev"], &stored()["updatedAt"]),
        (&json!(2), &stored()["missingSince"])
    );
    assert!(read_visible_rows(&store.test_connection(), "grades")
        .unwrap()
        .is_empty());
    assert!(read(&grade));
    assert_eq!((&stored()["rev"], &stored()["missingSince"]), (&json!(2), &Value::Null));

    let mut changed = grade.clone();
    changed["result"] = json!("95");
    assert!(read(&changed));
    assert_eq!((&stored()["rev"], &stored()["result"]), (&json!(3), &json!("95")));
}
