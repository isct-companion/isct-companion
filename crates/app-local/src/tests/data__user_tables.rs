use crate::store::*;
use crate::test_support::{
    data, manual_course, receive_old_copy, row, save_at, sync, with_json_rows, without_document,
};
use app_rules::merge::document::{field_key, Origin};
use app_rules::workspace::{contracts::CourseOverride, course_ids, fields::HISTORY};
use rusqlite::params;

const EVENTS: &str = "personal_events";
const OVERRIDES: &str = "course_overrides";
const COURSE: &str = "8892d064.2026.202601691";

fn event(title: &str) -> Value {
    json!({"title":title,"kind":"event","termId":"2026-3Q","room":"W1","days":[1,3],
        "startTime":"10:00","endTime":"11:00","color":"#526e91"})
}

fn course_edits() -> Value {
    json!({"sourceKey":COURSE,"courseId":COURSE,"title":"Physics","instructor":"Sato",
        "color":"#aa3355","lessonLog":[{"occurrence":"2026-04-13","sectionId":3}],
        "extraClasses":["2026-05-02"],"rooms":[{"slot":"2026-1Q:1:1-2","room":"W9","base":"W1"}]})
}

fn class_edit() -> Value {
    let class = json!({"date":"2026-10-12","time":{"periods":[3,4]}});
    let moved = json!({"date":"2026-10-13","time":{"clock":{"start":"18:00:00","end":"19:00:00"}}});
    json!({"courseId":COURSE,"target":{"slot":class,"added":false},
        "nearby":{"after":{"date":"2026-10-19","time":{"periods":[3,4]}}},
        "presence":{"base":true,"mine":false},"when":{"base":class,"mine":moved},
        "room":{"base":"W1","mine":"W9"},"mark":{"base":"class","mine":"quiz"},
        "title":{"mine":"Quiz 1"},"exam":{"mine":{"date":"2026-10-13","room":"W9"}},
        "placed":[json!({"slot":class,"added":false}).to_string()]})
}

/// A record of each table with every field a writer gives it.
fn samples() -> Vec<(&'static str, Value)> {
    vec![
        (EVENTS, event("Kept")),
        (OVERRIDES, course_edits()),
        ("session_records", class_edit()),
        (
            "manual_courses",
            json!({"id":"catalog-description:2026:202602431","kind":"course","termId":"2026-3Q",
                "offeringId":"202602431","sourceKey":"kyomu:202602431","lmsCourseId":42,
                "names":{"title":{"ja":"コンパイラ","en":"Compilers"},"instructor":{"en":"Sato"}},
                "code":"CSC.T273","title":"Compilers","instructor":"Sato","credits":1.5,
                "creditSplit":{"lecture":1,"exercise":0.5,"lab":0},"instructionLanguage":"ja-en",
                "color":"#556b8d","url":"https://example.org/syllabus",
                "meetings":[{"days":[2],"periods":[3,4],"startTime":"10:45","endTime":"12:25",
                    "room":"W5"}],
                "source":{"provider":"kyomu","externalId":"202602431"}}),
        ),
        (
            "schedule_overrides",
            json!({"targetKey":"reference:exams:2026:undergraduate:3q:42","targetKind":"exam",
                "courseId":COURSE,"date":"2026-11-30","periods":[3,4],"startTime":"10:45",
                "endTime":"12:25","room":"W9","title":"Final","hidden":false,"mark":"exam",
                "base":{"date":"2026-11-27","startTime":"10:45","endTime":"12:25","room":"W1",
                    "term":"2026-3Q","code":"PHY.Q206","kind":"exam","title":"Physics",
                    "courseId":COURSE},
                "exam":{"date":"2026-11-30","startTime":"10:45","endTime":"12:25","room":"W9"}}),
        ),
        (
            "manual_memberships",
            json!({"id":"lms-membership:42:2026-3Q","kind":"membership","termId":"2026-3Q",
                "courseId":COURSE,"status":"lms-member",
                "evidence":{"provider":"lms","externalId":"42"}}),
        ),
        (
            "subscriptions",
            json!({"id":"subscription:public:calendar","kind":"calendar",
                "url":"https://example.org/index.json","enabled":true}),
        ),
        (
            "intensive_schedules",
            json!({"courseId":COURSE,"from":"2026-08-03","to":"2026-08-05","periods":[1,8],
                "days":[{"date":"2026-08-04","periods":[1,4]},{"date":"2026-08-05","periods":null}],
                "room":"W935"}),
        ),
        (
            "assignment_marks",
            json!({"sourceKey":"lms:default:assignment:42","assignmentId":"lms-assignment:42",
                "hidden":true,"pinned":false,"completedAt":"2026-10-20T00:00:00.000Z"}),
        ),
        (
            "calendar_exceptions",
            json!({"date":"2026-10-12","type":"replacement","replacementDay":4,
                "label":"Thursday classes"}),
        ),
        (
            "plan_items",
            json!({"id":"catalog-plan:2026-3Q:202602431","kind":"plan-item",
            "termId":"2026-3Q","courseId":COURSE,"offeringId":"202602431","state":"planned"}),
        ),
    ]
}

/// What another device wrote into the record `id`, whatever its version.
fn write_field(store: &DataStore, table: &str, id: &str, field: &str, value: Value) {
    let edit = (field_key(table, id, field), value);
    store
        .write::<_, DataError>(None, |transaction| {
            let mut doc = user_document::load(transaction)?;
            user_document::write(transaction, &mut doc, vec![edit], ("later", Origin::Edit))
        })
        .unwrap();
}

fn held_field(store: &DataStore, table: &str, id: &str, field: &str) -> Value {
    let mut doc = store.user_document().unwrap();
    let now = app_infra::clock::now();
    let records = app_rules::merge::document::records_at(&mut doc, table, now).unwrap();
    records[id].0[field].value.clone()
}

/// The rows without their revisions, which count this store's own writes.
fn contents(store: &DataStore) -> Vec<Value> {
    let mut rows: Vec<Value> = samples()
        .into_iter()
        .flat_map(|(table, _)| store.user_rows(table).unwrap())
        .collect();
    for row in &mut rows {
        row.as_object_mut().unwrap().remove("rev");
    }
    rows
}

/// A field a writer gives and the struct lacks would be gone from every view.
#[test]
fn a_row_gives_back_every_field_its_writer_gave() {
    let store = data("columns-fields");
    for (table, sample) in samples() {
        let id = store.put_user_record(table, sample.clone()).unwrap()["id"].clone();
        let rows = store.user_rows(table).unwrap();
        let stored = row(&rows, id.as_str().unwrap());
        for (field, value) in sample.as_object().unwrap() {
            assert_eq!(&stored[field], value, "{table}.{field}");
        }
    }
}

/// An older store's rows, deleted ones and a later version's fields included,
/// are all there after its tables get their columns; whether or not the store
/// had a document yet.
#[test]
fn an_older_store_keeps_every_row_when_its_tables_get_columns() {
    let store = data("columns-upgrade");
    let directory = store.directory().to_owned();
    for (table, sample) in samples() {
        store.put_user_record(table, sample).unwrap();
    }
    let kept = store.user_rows(EVENTS).unwrap().remove(0);
    let id = kept["id"].as_str().unwrap();
    let deleted = store.put_user_record(EVENTS, event("Deleted")).unwrap();
    store
        .delete_user_record(EVENTS, deleted["id"].as_str().unwrap())
        .unwrap();
    write_field(&store, EVENTS, id, "later", json!({"deep": 1}));
    let before = contents(&store);
    assert_eq!(before.len(), samples().len() + 1);

    with_json_rows(&store);
    let connection = store.test_connection();
    let version: i64 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    connection
        .pragma_update(None, "user_version", 6000 + version % 1000)
        .unwrap();
    drop((store, connection));
    let store = DataStore::initialize_dir(directory.clone()).unwrap().0;
    assert_eq!(contents(&store), before);
    assert_eq!(held_field(&store, EVENTS, id, "later"), json!({"deep": 1}));

    without_document(&store);
    drop(store);
    let store = DataStore::initialize_dir(directory).unwrap().0;
    assert_eq!(contents(&store), before);
}

/// Scheduled tasks are in no document, so an upgrade converts the rows it has.
/// One this version cannot read is kept as it was, out of every view.
#[test]
fn an_older_store_keeps_its_scheduled_tasks() {
    let store = data("columns-tasks");
    let directory = store.directory().to_owned();
    let row = |id: &str, extra: Value| {
        let mut row = json!({"id":id,"rev":4,"updatedAt":"2026-05-01T00:00:00Z",
            "updatedBy":"device-a","name":"Weekly copy","action":"export",
            "schedule":"RRULE:FREQ=WEEKLY","enabled":true,"source":{"provider":"manual"}});
        row.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        row
    };
    let ran = json!({"hookId":"hook-1","lastOccurrenceAt":"2026-05-03T00:00:00Z",
        "lastRunAt":"2026-05-03T00:00:01Z","lastResult":"ok"});
    let rows = [
        row("ran", ran),
        row("removed", json!({"deletedAt":"2026-06-01T00:00:00Z","enabled":false})),
        row("strange", json!({"enabled":"sometimes"})),
    ];
    let connection = store.test_connection();
    connection
        .execute_batch(
            "DROP TABLE scheduled_tasks; DROP TABLE unread_records;
             CREATE TABLE scheduled_tasks (
               id TEXT PRIMARY KEY, name TEXT, action TEXT, hook_id TEXT, schedule TEXT,
               enabled INTEGER, last_run_at TEXT, last_result TEXT,
               value TEXT NOT NULL, hash TEXT NOT NULL, updated_at TEXT NOT NULL,
               updated_by TEXT NOT NULL, rev INTEGER NOT NULL, source TEXT, deleted_at TEXT
             );",
        )
        .unwrap();
    for row in &rows {
        connection
            .execute(
                "INSERT INTO scheduled_tasks(id,value,hash,updated_at,updated_by,rev,deleted_at)
                 VALUES(?1,?2,'h','2026-05-01T00:00:00Z','device-a',4,?3)",
                params![
                    row["id"].as_str(),
                    row.to_string(),
                    row["deletedAt"].as_str()
                ],
            )
            .unwrap();
    }
    let version = migrations::store_version(9, migrations::SCHOOL_SCHEMA_VERSION);
    connection
        .pragma_update(None, "user_version", version)
        .unwrap();
    drop((store, connection));

    let store = DataStore::initialize_dir(directory).unwrap().0;
    let stored = store.user_rows("scheduled_tasks").unwrap();
    assert_eq!(stored.len(), 2);
    for (stored, old) in stored.iter().zip(&rows) {
        let mut old = old.clone();
        old.as_object_mut().unwrap().remove("source");
        assert_eq!(*stored, old);
    }
    let kept: String = store
        .test_connection()
        .query_row("SELECT value FROM unread_records WHERE id='strange'", [], |row| row.get(0))
        .unwrap();
    assert_eq!(serde_json::from_str::<Value>(&kept).unwrap(), rows[2]);
}

/// The rows of a store without a document can name a course by the catalog
/// description saved with its plan, which only the old rows know.
#[test]
fn an_older_row_that_names_a_catalog_description_finds_its_course() {
    let store = data("columns-described");
    let directory = store.directory().to_owned();
    for (table, sample) in samples() {
        if matches!(table, "manual_courses" | "manual_memberships") {
            store.put_user_record(table, sample).unwrap();
        }
    }
    let described = store.user_rows("manual_courses").unwrap()[0]["id"].clone();
    let key = course_ids::offering_key(2026, "202602431").unwrap();
    let course = course_keys::lookup(&store.test_connection(), &key).unwrap();
    without_document(&store);
    store
        .test_connection()
        .execute(
            "UPDATE manual_memberships SET value=json_set(value, '$.courseId', ?1)",
            [described.as_str()],
        )
        .unwrap();
    drop(store);
    let store = DataStore::initialize_dir(directory).unwrap().0;
    let rows = store.user_rows("manual_memberships").unwrap();
    assert_eq!(rows[0]["courseId"].as_str(), course.as_deref());
}

/// The class rules read when each field was written, and that a change was
/// taken back before its lesson was known.
#[test]
fn a_class_change_says_when_its_fields_were_written_and_that_it_was_removed() {
    let store = data("columns-sessions");
    let saved = store
        .put_user_record("session_records", class_edit())
        .unwrap();
    assert!(saved["history"]["fields"]["room"].is_array());

    let removed = json!({"id":"taken-back","courseId":COURSE,"target":{},"rev":1,
        "updatedAt":"2026-10-01T00:00:00Z","updatedBy":"phone",
        "deletedAt":"2026-10-01T00:00:00Z"});
    receive_old_copy(&store, &json!({"tables": {"session_records": [removed]}})).unwrap();
    let rows = store.user_rows("session_records").unwrap();
    assert!(row(&rows, "taken-back")["deletedAt"].is_string());
}

/// 2 and 2.0 are one number of credits: saving another field writes neither
/// them nor the edits a view put on the course.
#[test]
fn renaming_a_course_leaves_its_credits_as_they_were_written() {
    let store = data("columns-credits");
    let credits = json!({"credits":2.0,"creditSplit":{"lecture":2.0,"exercise":0.0,"lab":0.0}});
    let made = manual_course("own", "2026-3Q", credits);
    let mut edit = store.put_user_record("manual_courses", made).unwrap();
    assert_eq!(edit["credits"], 2);
    let stamp = |field: &str| {
        let mut doc = store.user_document().unwrap();
        let now = app_infra::clock::now();
        let records =
            app_rules::merge::document::records_at(&mut doc, "manual_courses", now).unwrap();
        records["own"].0.get(field).map(|edit| edit.at.clone())
    };
    let written = stamp("credits").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(2));
    edit["title"] = json!("Renamed");
    edit["credits"] = json!(2.0);
    edit["overrides"] = json!({"title":"Shown"});
    let saved = store.put_user_record("manual_courses", edit).unwrap();
    assert_eq!(saved["title"], "Renamed");
    assert_eq!(stamp("credits").unwrap(), written);
    assert!(stamp("title").unwrap() > written);
    assert!(stamp("overrides").is_none() && saved.get("overrides").is_none());
}

/// Devices edit different fields of one record while a later version added a
/// field: each keeps what the others wrote.
#[test]
fn an_edit_keeps_what_other_devices_and_versions_wrote() {
    let (a, b) = (data("columns-a"), data("columns-b"));
    let made = a.put_user_record(EVENTS, event("Study")).unwrap();
    let id = made["id"].as_str().unwrap();
    a.put_user_record(OVERRIDES, course_edits()).unwrap();
    let course = a.user_rows(OVERRIDES).unwrap()[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    write_field(&a, EVENTS, id, "later", json!("new"));
    write_field(&a, OVERRIDES, &course, "later", json!("new"));
    sync(&a, &b);

    let edit = |store: &DataStore, table: &str, id: &str, field: &str, value: Value| {
        let mut edited = row(&store.user_rows(table).unwrap(), id).clone();
        edited[field] = value;
        let rev = edited["rev"].as_u64().unwrap();
        save_at(store, table, edited, rev).unwrap();
    };
    edit(&a, EVENTS, id, "title", json!("Seminar"));
    edit(&b, EVENTS, id, "room", json!("W2"));
    edit(&a, OVERRIDES, &course, "color", json!("#111111"));
    let added = json!([{"occurrence":"2026-04-13","sectionId":3},{"occurrence":"2026-04-20","sectionId":4}]);
    edit(&b, OVERRIDES, &course, "lessonLog", added.clone());
    sync(&a, &b);
    sync(&b, &a);

    for store in [&a, &b] {
        let events = store.user_rows(EVENTS).unwrap();
        assert_eq!((&events[0]["title"], &events[0]["room"]), (&json!("Seminar"), &json!("W2")));
        let courses = store.user_rows(OVERRIDES).unwrap();
        assert_eq!(courses[0]["color"], "#111111");
        assert_eq!(courses[0]["lessonLog"], added);
        assert_eq!(held_field(store, EVENTS, id, "later"), "new");
        assert_eq!(held_field(store, OVERRIDES, &course, "later"), "new");
    }
}

/// A record a later version changed beyond this one's reading has no row, and
/// an edit cannot take its place; it shows again once it can be read.
#[test]
fn a_record_this_version_cannot_read_is_neither_shown_nor_overwritten() {
    let store = data("columns-unread");
    let directory = store.directory().to_owned();
    let old = store.put_user_record(OVERRIDES, course_edits()).unwrap();
    let rev = old["rev"].as_u64().unwrap();
    let id = old["id"].as_str().unwrap().to_owned();
    write_field(&store, OVERRIDES, &id, "color", json!({"light":"#fff","dark":"#000"}));
    assert!(store.user_rows(OVERRIDES).unwrap().is_empty());

    let refused = store.put_user_record(OVERRIDES, course_edits());
    assert!(matches!(refused, Err(DataError::Compatibility(_))), "{refused:?}");
    assert_eq!(held_field(&store, OVERRIDES, &id, "color")["dark"], "#000");

    drop(store);
    let store = DataStore::initialize_dir(directory).unwrap().0;
    write_field(&store, OVERRIDES, &id, "color", json!("#222222"));
    let restored = store.user_rows(OVERRIDES).unwrap();
    assert_eq!(restored[0]["color"], "#222222");
    assert_eq!(restored[0]["rev"], rev + 1);
    assert!(matches!(save_at(&store, OVERRIDES, old, rev), Err(DataError::Conflict(_))));
    assert_eq!(hidden_count(&store), 0);
}

fn hidden_count(store: &DataStore) -> u64 {
    store
        .test_connection()
        .query_row("SELECT count(*) FROM user_hidden_revisions", [], |row| row.get(0))
        .unwrap()
}

#[test]
fn adding_hidden_revisions_keeps_existing_columns_and_revisions() {
    let store = data("columns-v7");
    let directory = store.directory().to_owned();
    let mut edit = store.put_user_record(EVENTS, event("Before")).unwrap();
    edit["title"] = json!("After");
    let saved = store.put_user_record(EVENTS, edit).unwrap();
    assert_eq!(saved["rev"], 2);
    let connection = store.test_connection();
    connection
        .execute_batch("DROP TABLE user_hidden_revisions")
        .unwrap();
    let version = migrations::store_version(7, migrations::SCHOOL_SCHEMA_VERSION);
    connection
        .pragma_update(None, "user_version", version)
        .unwrap();
    drop((store, connection));
    let store = DataStore::initialize_dir(directory).unwrap().0;
    assert_eq!(store.user_rows(EVENTS).unwrap(), vec![saved]);
    assert_eq!(hidden_count(&store), 0);
}

#[test]
fn editing_and_restoring_keep_unknown_fields_inside_a_room_and_on_the_record() {
    let store = data("columns-room");
    let saved = store.put_user_record(OVERRIDES, course_edits()).unwrap();
    let id = saved["id"].as_str().unwrap();
    let mut room = saved["rooms"][0].clone();
    let key = format!("rooms/{}", room["slot"].as_str().unwrap());
    room["later"] = json!(42);
    write_field(&store, OVERRIDES, id, &key, room);
    write_field(&store, OVERRIDES, id, "later", json!({"future":1}));
    let before = store.export_document().unwrap();
    let mut edit = store.user_rows(OVERRIDES).unwrap().remove(0);
    let rev = edit["rev"].as_u64().unwrap();
    edit["rooms"][0]["room"] = json!("W10");
    save_at(&store, OVERRIDES, edit, rev).unwrap();
    assert_eq!(held_field(&store, OVERRIDES, id, &key)["later"], 42);

    let snapshot = store.export_document().unwrap();
    let exported = &snapshot["tables"][OVERRIDES][0];
    assert_eq!(
        exported[HISTORY]["fields"]["later"],
        before["tables"][OVERRIDES][0][HISTORY]["fields"]["later"]
    );
    assert_eq!(exported["later"]["future"], 1);
    assert_eq!(exported["rooms"][0]["later"], 42);
    assert_eq!(exported["rooms"][0]["room"], "W10");
    crate::backup::BackupService::new(store.clone())
        .restore(&snapshot, WorkspaceChangeSource::CloudRestore)
        .unwrap();
    assert_eq!(held_field(&store, OVERRIDES, id, &key)["later"], 42);
    assert_eq!(held_field(&store, OVERRIDES, id, "later")["future"], 1);
}

#[test]
fn renaming_cannot_overwrite_an_unreadable_destination() {
    let store = data("unread-destination");
    let table = "calendar_exceptions";
    let exception = |date: &str| json!({"date":date,"type":"no-class","label":"Class"});
    let mut source = store
        .put_user_record(table, exception("2026-06-04"))
        .unwrap();
    let target = store
        .put_user_record(table, exception("2026-06-05"))
        .unwrap();
    let id = target["id"].as_str().unwrap();
    write_field(&store, table, id, "label", json!({"en":"Hidden"}));
    source["date"] = target["date"].clone();
    let refused = store.put_user_record(table, source);
    assert!(matches!(refused, Err(DataError::Compatibility(_))));
    assert_eq!(held_field(&store, table, id, "label")["en"], "Hidden");
    assert_eq!(store.user_rows(table).unwrap()[0]["date"], "2026-06-04");

    // The destination still exists even when its date cannot give it an id.
    write_field(&store, table, id, "date", json!({"day":"2026-06-05"}));
    let mut source = store.user_rows(table).unwrap().remove(0);
    source["date"] = target["date"].clone();
    let refused = store.put_user_record(table, source);
    assert!(matches!(refused, Err(DataError::Compatibility(_))));
}

/// A newer version can add a value to a field with a fixed set of them. The
/// record stays in the lists and the backups, and an edit keeps the value.
#[test]
fn a_record_with_a_value_of_a_newer_version_stays_readable() {
    let store = data("newer-value");
    let placement = json!({"kind":"membership","termId":"2026-1Q","courseId":"own",
        "status":"declared","evidence":{"provider":"manual"}});
    let plan = json!({"kind":"plan-item","termId":"2026-1Q","courseId":"own","state":"planned"});
    let day = json!({"date":"2026-06-04","type":"no-class","label":"Trip"});
    let change = json!({"targetKey":"reference:final","targetKind":"exam","mark":"exam",
        "hidden":false});
    let newer = [
        ("manual_memberships", placement, "status"),
        ("plan_items", plan, "state"),
        ("calendar_exceptions", day, "type"),
        ("schedule_overrides", change, "mark"),
    ];
    for (table, record, field) in &newer {
        let stored = store.put_user_record(table, record.clone()).unwrap();
        write_field(&store, table, stored["id"].as_str().unwrap(), field, json!("later"));
    }
    let directory = store.directory().to_owned();
    drop(store);
    let store = DataStore::initialize_dir(directory).unwrap().0;

    let backup = store.export_document().unwrap();
    let restored = data("newer-value-restored");
    crate::backup::BackupService::new(restored.clone())
        .restore(&backup, WorkspaceChangeSource::CloudRestore)
        .unwrap();
    for (table, _, field) in &newer {
        for store in [&store, &restored] {
            let rows = store.user_rows(table).unwrap();
            assert_eq!(rows.len(), 1, "{table}");
            assert_eq!(rows[0][*field], "later", "{table}");
        }
    }

    let mut edited = store.user_rows("calendar_exceptions").unwrap().remove(0);
    edited["label"] = json!("Excursion");
    let saved = store
        .put_user_record("calendar_exceptions", edited)
        .unwrap();
    assert_eq!(saved["type"], "later");
}

/// A correction goes by its exam, so a new one, which names no record, cannot
/// take the place of one whose published facts this version cannot read.
#[test]
fn a_new_correction_cannot_replace_one_this_version_cannot_read() {
    let store = data("unread-correction");
    let table = "schedule_overrides";
    let correction = |date: &str| json!({"targetKey":"reference:final","targetKind":"exam","date":date,"hidden":false});
    let stored = store
        .put_user_record(table, correction("2026-04-14"))
        .unwrap();
    let id = stored["id"].as_str().unwrap();
    write_field(&store, table, id, "base", json!({"date":"2026-04-10"}));
    assert!(store.user_rows(table).unwrap().is_empty());

    let refused = store.put_user_record(table, correction("2026-04-15"));
    assert!(matches!(refused, Err(DataError::Compatibility(_))), "{refused:?}");
    assert_eq!(held_field(&store, table, id, "base")["date"], "2026-04-10");
}

#[test]
fn the_conversion_of_old_class_changes_reads_the_id_a_row_was_made_with() {
    let store = data("columns-legacy-id");
    let mut edits = course_edits();
    edits["id"] = json!("made-on-an-old-version");
    edits["rev"] = json!(1);
    edits["updatedAt"] = json!("2026-10-01T00:00:00Z");
    edits["updatedBy"] = json!("phone");
    edits["extraClasses"] = json!(["2026-10-05"]);
    receive_old_copy(&store, &json!({"tables": {OVERRIDES: [edits]}})).unwrap();
    let rows = store
        .write(None, |transaction| {
            let cache = &user_document::Cache::default();
            WorkspaceWrite {
                transaction,
                cache,
                actor: "test",
            }
            .written_rows::<CourseOverride>()
        })
        .unwrap();
    assert_eq!(rows[0].0["legacyId"], "made-on-an-old-version");
}

#[test]
fn duplicate_meetings_keep_their_own_unknown_fields_on_a_title_edit() {
    let store = data("audit-duplicate-meetings");
    let table = "manual_courses";
    let course = manual_course("own", "2026-3Q", json!({}));
    store.put_user_record(table, course).unwrap();

    // To this version the two meetings have the same time and room.
    let first = json!({"days":[2],"periods":[3,4],"startTime":"10:45","endTime":"12:25",
        "room":"W5","later":"week-A"});
    let mut second = first.clone();
    second["later"] = json!("week-B");
    let meetings = json!([first, second]);
    write_field(&store, table, "own", "meetings", meetings.clone());

    let mut edit = store.user_rows(table).unwrap().remove(0);
    let rev = edit["rev"].as_u64().unwrap();
    edit["title"] = json!("Only the title changed");
    save_at(&store, table, edit, rev).unwrap();
    assert_eq!(held_field(&store, table, "own", "meetings"), meetings);
}

#[test]
fn a_backup_taken_with_an_unknown_language_cannot_delete_a_course() {
    let store = data("audit-backup-future-language");
    let table = "manual_courses";
    let course = manual_course("own", "2026-3Q", json!({}));
    store.put_user_record(table, course).unwrap();
    write_field(&store, table, "own", "instructionLanguage", json!("zh"));
    assert_eq!(held_field(&store, table, "own", "instructionLanguage"), "zh");

    let backup = store.export_document().unwrap();
    // The course is readable again when the person restores the backup.
    write_field(&store, table, "own", "instructionLanguage", json!("ja"));
    assert!(store.user_rows(table).unwrap()[0]["deletedAt"].is_null());
    crate::backup::BackupService::new(store.clone())
        .restore(&backup, WorkspaceChangeSource::CloudRestore)
        .unwrap();
    let rows = store.user_rows(table).unwrap();
    assert!(
        rows.iter()
            .any(|row| row["id"] == "own" && row["deletedAt"].is_null()),
        "backup entries = {}, restored courses = {rows:?}",
        backup["tables"][table]
    );
}

#[test]
fn an_id_outside_sqlite_integer_range_does_not_lock_out_an_old_store() {
    let store = data("audit-upgrade-large-id");
    let directory = store.directory().to_owned();
    let course = manual_course("own", "2026-3Q", json!({}));
    let mut row = store.put_user_record("manual_courses", course).unwrap();
    store.put_user_record(EVENTS, event("Keep me")).unwrap();
    without_document(&store);
    row["lmsCourseId"] = json!(9223372036854775808u64);
    store
        .test_connection()
        .execute("UPDATE manual_courses SET value=?1 WHERE id='own'", [row.to_string()])
        .unwrap();
    drop(store);
    let reopened = DataStore::initialize_dir(directory).unwrap().0;
    assert_eq!(reopened.user_rows(EVENTS).unwrap()[0]["title"], "Keep me");
    assert_eq!(
        held_field(&reopened, "manual_courses", "own", "lmsCourseId"),
        json!(9223372036854775808u64)
    );
    assert!(reopened.user_rows("manual_courses").unwrap().is_empty());
    let backup = reopened.export_document().unwrap();
    assert_eq!(unread_value(&backup, "own", "lmsCourseId"), json!(9223372036854775808u64));
}

/// The field `unit` of the record `id` among those a backup's writer could not read.
fn unread_value(backup: &Value, id: &str, unit: &str) -> Value {
    let unread = backup["unread"].as_array().unwrap();
    let field = unread
        .iter()
        .find(|edit| edit["id"] == id && edit["unit"] == unit);
    field.map_or(Value::Null, |edit| edit["value"].clone())
}

/// One record a newer version wrote neither stops the backup nor is lost from
/// it, and a backup from before it can still be restored.
#[test]
fn a_record_this_version_cannot_read_is_backed_up_and_restored_with_the_rest() {
    let writer = data("backup-writer");
    let peer = data("backup-peer");
    let saved = writer.put_user_record(EVENTS, event("Study")).unwrap();
    let id = saved["id"].as_str().unwrap();
    let backup = crate::backup::BackupService::new(writer.clone());
    let path = backup.write_scheduled(writer.directory()).unwrap();
    let previous: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    sync(&writer, &peer);
    write_field(&peer, EVENTS, id, "title", json!({"later":"Seminar"}));
    sync(&peer, &writer);
    assert!(writer.user_rows(EVENTS).unwrap().is_empty());
    write_field(&writer, EVENTS, id, "future", json!("kept"));
    let path = backup.write_scheduled(writer.directory()).unwrap();
    let unread: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(unread["tables"][EVENTS], json!([]));

    // The person goes back to what this version can read.
    backup
        .restore(&previous, WorkspaceChangeSource::CloudRestore)
        .unwrap();
    assert_eq!(writer.user_rows(EVENTS).unwrap()[0]["title"], "Study");
    assert_eq!(held_field(&writer, EVENTS, id, "future"), "kept");

    // A deletion in an unreadable record still applies to a visible copy.
    let deleted = "2026-11-16T10:30:00Z";
    write_field(&peer, EVENTS, id, "deletedAt", json!(deleted));
    backup
        .restore(&peer.export_document().unwrap(), WorkspaceChangeSource::CloudRestore)
        .unwrap();
    assert_eq!(held_field(&writer, EVENTS, id, "deletedAt"), deleted);

    // And forward again, here and on a device that never had the record.
    let other = data("backup-other");
    for store in [&writer, &other] {
        crate::backup::BackupService::new(store.clone())
            .restore(&unread, WorkspaceChangeSource::CloudRestore)
            .unwrap();
        assert!(store.user_rows(EVENTS).unwrap().is_empty());
        assert_eq!(held_field(store, EVENTS, id, "title"), json!({"later":"Seminar"}));
        assert_eq!(held_field(store, EVENTS, id, "room"), "W1");
    }
    assert!(held_field(&writer, EVENTS, id, "deletedAt").is_null());
    sync(&writer, &peer);
    write_field(&peer, EVENTS, id, "title", json!("Seminar"));
    sync(&peer, &writer);
    let copy = backup.snapshot().unwrap();
    assert_eq!(copy["tables"][EVENTS][0]["title"], "Seminar");
    assert!(
        writer.user_rows(EVENTS).unwrap()[0]["rev"]
            .as_u64()
            .unwrap()
            > saved["rev"].as_u64().unwrap()
    );
}

#[test]
fn an_incompatible_document_is_refused_and_an_unknown_table_is_backed_up() {
    use automerge::{transaction::Transactable, ROOT};
    let store = data("unknown-format");
    store.put_user_record(EVENTS, event("Mine")).unwrap();
    let backup = store.export_document().unwrap();
    let before = store.document_info().unwrap();
    let mut future = store.user_document().unwrap();
    future.put(ROOT, "format", "999").unwrap();
    future.commit();
    assert!(store
        .merge_document(&mut future, WorkspaceChangeSource::CloudSync)
        .is_err());
    assert!(store
        .restore(future, None, WorkspaceChangeSource::CloudRestore)
        .is_err());
    assert_eq!(store.document_info().unwrap(), before);
    assert_eq!(store.export_document().unwrap()["tables"], backup["tables"]);
    write_field(&store, "future_table", "new", "notes", json!("other version"));
    let backup = store.export_document().unwrap();
    let other = data("unknown-table");
    crate::backup::BackupService::new(other.clone())
        .restore(&backup, WorkspaceChangeSource::CloudRestore)
        .unwrap();
    for store in [store, other] {
        assert_eq!(held_field(&store, "future_table", "new", "notes"), "other version");
        assert_eq!(store.user_rows(EVENTS).unwrap()[0]["title"], "Mine");
    }
}

/// A failure after the user upgrade must roll back *both* formats. The
/// checkpoint and its incremental edits are the original source of truth.
#[test]
fn interrupted_upgrade_keeps_the_old_store_and_retries_without_duplicate_edits() {
    let store = data("upgrade-retry");
    let directory = store.directory().to_owned();
    let path = store.paths().store_db();
    let event = store.put_user_record(EVENTS, event("Kept")).unwrap();
    let id = event["id"].as_str().unwrap();
    write_field(&store, EVENTS, id, "future", json!({"nested":[3,4]}));
    store
        .put_workspace_setting("devicePreferences", json!({"density":"comfortable"}))
        .unwrap();
    store
        .put_workspace_setting("preference.theme", json!("moss"))
        .unwrap();
    let before = store.document_info().unwrap();
    let original = contents(&store);
    let rev = store.user_rows(EVENTS).unwrap()[0]["rev"].as_u64().unwrap();
    let old = migrations::store_version(10, migrations::SCHOOL_SCHEMA_VERSION - 2);
    let db = store.test_connection();
    let device = read_setting(&db, "deviceId").unwrap().unwrap();
    let changes = |db: &Connection| {
        db.query_row("SELECT count(*) FROM user_changes WHERE seq>0", [], |r| r.get::<_, i64>(0))
            .unwrap()
    };
    let pending = changes(&db);
    assert!(pending > 0);
    db.execute_batch(
        "ALTER TABLE personal_events RENAME COLUMN room TO former_room;
         CREATE TABLE settings AS SELECT * FROM synced_settings UNION ALL SELECT * FROM local_settings;
         DROP TABLE synced_settings;
         DROP TABLE local_settings;
         DROP TABLE school_identity;
         INSERT INTO settings VALUES ('kyomuAcademicIdentity','{}','h','t','kyomu',3,'kyomu',NULL);
         INSERT INTO settings VALUES ('unknownDeviceKey','[1,2]','h','t','local',7,NULL,NULL);
         INSERT INTO merge_state VALUES (1);
         CREATE TRIGGER interrupt_upgrade BEFORE DELETE ON merge_state
         BEGIN SELECT RAISE(ABORT,'interrupt'); END;"
    ).unwrap();
    db.pragma_update(None, "user_version", old).unwrap();
    drop((db, store));
    assert!(DataStore::initialize_dir(directory.clone()).is_err());
    let db = Connection::open(path).unwrap();
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        old
    );
    assert_eq!(
        db.query_row("SELECT rev FROM settings WHERE key='unknownDeviceKey'", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        7
    );
    assert_eq!(changes(&db), pending);
    db.execute_batch("DROP TRIGGER interrupt_upgrade").unwrap();
    drop(db);

    for _ in 0..2 {
        let store = DataStore::initialize_dir(directory.clone()).unwrap().0;
        assert_eq!(store.document_info().unwrap(), before);
        assert_eq!(contents(&store), original);
        assert_eq!(store.user_rows(EVENTS).unwrap()[0]["rev"], rev + 1);
        assert_eq!(held_field(&store, EVENTS, id, "future"), json!({"nested":[3,4]}));
        let db = store.test_connection();
        assert_eq!(changes(&db), pending);
        assert_eq!(read_setting(&db, "deviceId").unwrap(), Some(device.clone()));
        assert_eq!(read_setting(&db, "unknownDeviceKey").unwrap(), Some(json!([1, 2])));
        assert_eq!(read_setting(&db, "kyomuAcademicIdentity").unwrap(), Some(json!({})));
        assert_eq!(
            read_setting(&db, "devicePreferences").unwrap().unwrap()["density"],
            "comfortable"
        );
        assert_eq!(read_setting(&db, "preference.theme").unwrap(), Some(json!("moss")));
        let backup = store.export_document().unwrap();
        for key in [
            "deviceId",
            "kyomuAcademicIdentity",
            "unknownDeviceKey",
            "devicePreferences",
        ] {
            assert!(!backup["tables"]["settings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["key"] == key));
        }
    }
}

#[test]
fn a_peer_cannot_overwrite_an_unreadable_preference_from_its_fallback() {
    let writer = data("theme-writer");
    let peer = data("theme-reader");
    let key = "preference.theme";
    writer.put_workspace_setting(key, json!("moss")).unwrap();
    sync(&writer, &peer);
    let earlier = peer.user_document().unwrap();
    write_field(&writer, "settings", key, "value", json!("later-theme"));
    sync(&writer, &peer);
    assert_eq!(peer.load_workspace().unwrap()["settings"]["theme"], "moss");
    assert!(peer.put_workspace_setting(key, json!("paper")).is_err());
    peer.put_user_record(EVENTS, event("Unrelated")).unwrap();
    let backup = peer.export_document().unwrap();
    assert_eq!(unread_value(&backup, key, "value"), "later-theme");
    let settings = backup["tables"]["settings"].as_array().unwrap();
    assert!(!settings.iter().any(|row| row["key"] == key));
    sync(&peer, &writer);
    assert_eq!(held_field(&writer, "settings", key, "value"), "later-theme");
    assert_eq!(writer.user_rows(EVENTS).unwrap()[0]["title"], "Unrelated");
    write_field(&writer, "settings", key, "value", json!("warm"));
    sync(&writer, &peer);
    peer.put_workspace_setting(key, json!("paper")).unwrap();

    // A restore may replace what an ordinary edit must not, either way.
    let service = crate::backup::BackupService::new(peer.clone());
    service
        .restore(&backup, WorkspaceChangeSource::CloudRestore)
        .unwrap();
    assert_eq!(held_field(&peer, "settings", key, "value"), "later-theme");
    peer.restore(earlier, None, WorkspaceChangeSource::CloudRestore)
        .unwrap();
    assert_eq!(held_field(&peer, "settings", key, "value"), "moss");
}

#[test]
fn restoring_a_copy_older_than_a_field_preserves_it_but_respects_an_explicit_clear() {
    let store = data("restore-new-field");
    let saved = store.put_user_record(EVENTS, event("Original")).unwrap();
    let id = saved["id"].as_str().unwrap();
    let older = store.user_document().unwrap();
    let profile = |value| write_field(&store, "settings", "academicProfile", "value/future", value);
    let current = || held_field(&store, "settings", "academicProfile", "value/future");
    profile(json!("new profile field"));
    write_field(&store, EVENTS, id, "later", json!("new field"));
    write_field(&store, EVENTS, id, "title", json!("Changed"));
    store
        .restore(older, None, WorkspaceChangeSource::CloudRestore)
        .unwrap();
    assert_eq!(held_field(&store, EVENTS, id, "later"), "new field");
    assert_eq!(current(), "new profile field");
    assert_eq!(held_field(&store, EVENTS, id, "title"), "Original");

    profile(Value::Null);
    write_field(&store, EVENTS, id, "later", Value::Null);
    let cleared = store.export_document().unwrap();
    profile(json!("changed"));
    write_field(&store, EVENTS, id, "later", json!("newer field"));
    crate::backup::BackupService::new(store.clone())
        .restore(&cleared, WorkspaceChangeSource::CloudRestore)
        .unwrap();
    assert!(held_field(&store, EVENTS, id, "later").is_null());
    assert!(current().is_null());
}

#[test]
fn a_synced_setting_missing_from_sqlite_survives_backup_and_restore() {
    let store = data("missing-pref");
    let key = "preference.theme";
    store.put_workspace_setting(key, json!("moss")).unwrap();
    store
        .test_connection()
        .execute("DELETE FROM synced_settings WHERE key=?1", [key])
        .unwrap();
    let other = data("restored-pref");
    crate::backup::BackupService::new(other.clone())
        .restore(&store.export_document().unwrap(), WorkspaceChangeSource::CloudRestore)
        .unwrap();
    assert_eq!(read_setting(&other.test_connection(), key).unwrap(), Some(json!("moss")));
}

#[test]
fn a_truncated_change_blocks_the_upgrade_before_the_version_stamp_commits() {
    let store = data("upgrade-checkpoint");
    let directory = store.directory().to_owned();
    let path = store.paths().store_db();
    store.put_user_record(EVENTS, event("Recover me")).unwrap();
    let db = store.test_connection();
    let old = migrations::store_version(10, migrations::SCHOOL_SCHEMA_VERSION);
    let delta: Vec<u8> = db
        .query_row("SELECT data FROM user_changes WHERE seq>0 ORDER BY seq DESC LIMIT 1", [], |r| {
            r.get(0)
        })
        .unwrap();
    db.execute(
        "UPDATE user_changes SET data=x'' WHERE seq=(SELECT max(seq) FROM user_changes)",
        [],
    )
    .unwrap();
    db.pragma_update(None, "user_version", old).unwrap();
    drop((db, store));
    assert!(DataStore::initialize_dir(directory.clone()).is_err());
    let db = Connection::open(path).unwrap();
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        old
    );
    assert_eq!(
        db.query_row("SELECT title FROM personal_events", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "Recover me"
    );
    db.execute(
        "UPDATE user_changes SET data=?1 WHERE seq=(SELECT max(seq) FROM user_changes)",
        [delta],
    )
    .unwrap();
    drop(db);
    let store = DataStore::initialize_dir(directory).unwrap().0;
    assert_eq!(store.user_rows(EVENTS).unwrap()[0]["title"], "Recover me");
}
