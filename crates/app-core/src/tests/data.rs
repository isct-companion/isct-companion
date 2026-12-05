use super::*;

// A read holds its snapshot of every table without holding a commit up. A commit
// across the three groups lands while the read is open and the read still sees
// none of it, in any order it reads them; the next read sees all of it. Rollback
// journals made the two wait 10 seconds for each other and fail, and a log per
// file showed a mix of the two states.
#[test]
fn a_read_neither_holds_up_a_commit_nor_sees_part_of_it() {
    let store = store("read-snapshot");
    let mut reader = store.connections.open_reader().unwrap();
    let count = |connection: &Connection, table: &str| {
        connection
            .query_row(
                &format!("SELECT count(*) FROM {table} WHERE {}", marker(table)),
                [],
                |row| row.get::<_, i64>(0),
            )
            .unwrap()
    };
    fn marker(table: &str) -> &'static str {
        match table {
            "settings" => "key='snapshot'",
            "registrations" => "id='snapshot'",
            _ => "dataset='snapshot'",
        }
    }
    let transaction = reader.transaction().unwrap();
    assert_eq!(count(&transaction, "registrations"), 0);
    let started = std::time::Instant::now();
    store
        .write::<_, DataError>(None, |write| {
            write.execute_batch(
                "INSERT INTO settings VALUES ('snapshot', '1', '', '', '', 1, NULL, NULL);
                 INSERT INTO registrations VALUES ('snapshot', '{}', '', '', '', 1, NULL, NULL, NULL, NULL);
                 INSERT INTO dataset_state (dataset, key) VALUES ('snapshot', 'all');",
            )?;
            Ok(())
        })
        .unwrap();
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "the commit waited {:?}",
        started.elapsed()
    );
    for table in ["settings", "dataset_state", "registrations"] {
        assert_eq!(count(&transaction, table), 0, "{table}");
    }
    transaction.finish().unwrap();
    for table in ["settings", "dataset_state", "registrations"] {
        assert_eq!(count(&reader, table), 1, "{table}");
    }
}

#[test]
fn corrupt_stored_rows_are_storage_failures() {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(
            "CREATE TABLE personal_events (id TEXT, value TEXT);
             CREATE TABLE assignments (id TEXT, value TEXT, missing_since TEXT);
             INSERT INTO personal_events VALUES ('broken', 'not JSON');
             INSERT INTO assignments VALUES ('broken', 'not JSON', NULL);",
        )
        .unwrap();
    for result in [
        read_rows(&connection, "personal_events"),
        read_visible_rows(&connection, "assignments"),
    ] {
        let error = result.unwrap_err();
        assert!(matches!(error, DataError::Storage(_)));
        assert!(error.to_string().ends_with("contains invalid JSON"));
    }
}
use std::fs;

fn store(name: &str) -> DataStore {
    let path = std::env::temp_dir().join(format!("isct-companion-{name}-{}", Uuid::new_v4()));
    DataStore::initialize_dir(path).unwrap().0
}

#[test]
fn configured_clock_fills_legacy_rows_without_retiming_explicit_meetings() {
    let mut teaching_periods = crate::schedule::default_teaching_periods();
    teaching_periods[2].start_time = "13:00".into();
    let mut workspace = json!({
        "academicProfile":{"teachingPeriods":teaching_periods},
        "courses":[{"meetings":[
            {"periods":[5,6,7,8], "startTime":"", "endTime":""},
            {"periods":[], "startTime":"07:30", "endTime":"09:00"}
        ]}]
    });
    normalize_meeting_clocks(&mut workspace).unwrap();
    assert_eq!(workspace["courses"][0]["meetings"][0]["startTime"], "13:00");
    assert_eq!(workspace["courses"][0]["meetings"][0]["endTime"], "17:05");
    assert_eq!(workspace["courses"][0]["meetings"][1]["startTime"], "07:30");
    assert_eq!(workspace["courses"][0]["meetings"][1]["endTime"], "09:00");
}

// Early releases offered OneDrive and may have stored it as the backup
// provider. Such a row must still load, and saving the settings again must
// not be refused for a value the person can no longer change.
#[test]
fn a_retired_cloud_provider_reads_and_saves_as_none() {
    let store = store("retired-provider");
    let mut cloud = store.load_workspace().unwrap()["settings"]["cloud"].clone();
    cloud["provider"] = json!("onedrive");
    cloud["conflict"] = json!("keep-current");
    store
        .write(None, |transaction| {
            records::save_setting(transaction, "cloud", &cloud, "old-device").map(|_| ())
        })
        .unwrap();
    let workspace = store.load_workspace().unwrap();
    assert_eq!(workspace["settings"]["cloud"]["provider"], "none");
    assert_eq!(workspace["settings"]["cloud"]["conflict"], "keep-current");
    store.put_workspace_setting("cloud", cloud).unwrap();
    assert_eq!(
        store.load_workspace().unwrap()["settings"]["cloud"]["provider"],
        "none"
    );
}

#[test]
fn cloud_merge_preserves_offline_edits_device_state_and_concurrent_local_writes() {
    let a = store("cloud-a");
    let b = store("cloud-b");
    a.put_workspace_setting("devicePreferences", json!({"density":"compact"}))
        .unwrap();
    b.put_workspace_setting("devicePreferences", json!({"density":"comfortable"}))
        .unwrap();
    let row_a = a
        .put_user_record(
            "personal_events",
            json!({"title":"A","kind":"event","termId":"2026-3Q","room":"","days":[1],"startTime":"10:00","endTime":"11:00"}),
        )
        .unwrap();
    b.put_user_record(
        "personal_events",
        json!({"title":"B","kind":"event","termId":"2026-3Q","room":"","days":[1],"startTime":"10:00","endTime":"11:00"}),
    )
    .unwrap();
    let exported_a: Value = a.export_document().unwrap();
    let exported_b: Value = b.export_document().unwrap();
    a.delete_user_record("personal_events", row_a["id"].as_str().unwrap())
        .unwrap();
    a.merge_cloud_data(
        &cloud_merge::merge(&exported_a, &exported_b),
        crate::data::WorkspaceChangeSource::CloudSync,
    )
    .unwrap();
    let latest: Value = a.export_document().unwrap();
    b.merge_cloud_data(&latest, crate::data::WorkspaceChangeSource::CloudSync)
        .unwrap();
    assert_eq!(
        a.user_rows("personal_events")
            .unwrap()
            .iter()
            .filter(|row| row.get("deletedAt").is_none())
            .count(),
        1
    );
    assert_eq!(
        a.user_rows("personal_events").unwrap(),
        b.user_rows("personal_events").unwrap()
    );
    assert_eq!(
        a.load_workspace().unwrap()["settings"]["density"],
        "compact"
    );
    assert_eq!(
        b.load_workspace().unwrap()["settings"]["density"],
        "comfortable"
    );
    assert_eq!(
        latest["tables"]["personal_events"]
            .as_array()
            .unwrap()
            .len(),
        2
    ); // includes tombstone
    let _ = fs::remove_dir_all(a.directory());
    let _ = fs::remove_dir_all(b.directory());
}

#[test]
fn keeps_a_resolved_folder_listing_once_and_reads_it_back() {
    let store = store("folder-files");
    let url = "https://lms.s.isct.ac.jp/2025/mod/folder/view.php?id=9";
    {
        let connection = store.test_connection();
        connection
            .execute(
                "INSERT INTO lms_items (id,value,hash,updated_at,updated_by,rev,source)
                     VALUES ('m9',?1,'h','2026-10-01T00:00:00Z','lms',1,'lms')",
                [json!({"id":"m9","cmid":9,"module":"folder","url":url}).to_string()],
            )
            .unwrap();
    }
    let files = vec![crate::contracts::FolderFile {
        name: "20260928.zip".into(),
        url: "https://lms.s.isct.ac.jp/2025/pluginfile.php/1/mod_folder/content/0/20260928.zip"
            .into(),
    }];
    assert!(store.update_lms_folder_files(9, url, &files).unwrap());
    // The same listing again is not a change.
    assert!(!store.update_lms_folder_files(9, url, &files).unwrap());
    let row = store.lms_material_for_url(url).unwrap().unwrap();
    assert_eq!(row["rev"], 2);
    assert_eq!(row["folderFiles"][0]["name"], "20260928.zip");
    // A different source URL never takes another material's listing.
    assert!(!store
        .update_lms_folder_files(
            9,
            "https://lms.s.isct.ac.jp/2025/mod/folder/view.php?id=10",
            &files
        )
        .unwrap());
}

#[test]
fn current_term_uses_profile_then_calendar_then_selected_term() {
    let date = chrono::NaiveDate::from_ymd_opt(2026, 6, 4).unwrap();
    let profile = json!({
        "academicProfile": {"years":[{"academicYear":2026,"quarterStarts":{
            "1Q":"2026-04-01","2Q":"2026-06-05","3Q":"2026-10-01","4Q":"2026-12-01"
        }}]},
        "academicCalendar":[{"date":"2026-06-01","type":"quarter-start","academicYear":2026,"quarter":"2Q"}]
    });
    assert_eq!(current_term_for(&profile, date).as_deref(), Some("2026-1Q"));
    let calendar = json!({
        "academicProfile":{"years":[]},
        "academicCalendar":[{"date":"2026-06-01","type":"quarter-start","academicYear":2026,"quarter":"2Q"}]
    });
    assert_eq!(
        current_term_for(&calendar, date).as_deref(),
        Some("2026-2Q")
    );
    assert_eq!(
        current_term_for(
            &json!({
                "selectedTerm":"2027-3Q",
                "academicProfile":{"years":[{"academicYear":2027,"quarterStarts":{
                    "1Q":"","2Q":"","3Q":"","4Q":""
                }}]},
                "academicCalendar":[]
            }),
            chrono::NaiveDate::from_ymd_opt(2027, 2, 1).unwrap()
        ),
        Some("2027-3Q".to_string())
    );
}

#[test]
fn installs_reference_refresh_as_a_user_controllable_scheduled_task() {
    let store = store("reference-refresh-task");
    let workspace = store.load_workspace().unwrap();
    let tasks = workspace["scheduledTasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 2);
    let reference = tasks
        .iter()
        .find(|task| task["id"] == "builtin:reference-subscriptions")
        .unwrap();
    assert_eq!(reference["action"], "reference-refresh");
    assert_eq!(reference["enabled"], true);
    let lms = tasks
        .iter()
        .find(|task| task["id"] == "builtin:lms-background-refresh")
        .unwrap();
    assert_eq!(lms["action"], "lms-refresh");
    assert_eq!(lms["enabled"], false);

    store
        .delete_user_record("scheduled_tasks", "builtin:reference-subscriptions")
        .unwrap();
    // The next launch writes defaults again; a deleted built-in stays deleted.
    let directory = store.directory().to_path_buf();
    drop(store);
    let store = DataStore::initialize_dir(directory).unwrap().0;
    let workspace = store.load_workspace().unwrap();
    let tasks = workspace["scheduledTasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 2);
    assert!(tasks
        .iter()
        .find(|task| task["id"] == "builtin:reference-subscriptions")
        .unwrap()["deletedAt"]
        .is_string());
    let _ = fs::remove_dir_all(store.directory());
}

#[test]
fn checked_record_mutations_reject_stale_writers() {
    let store = store("record-conflict");
    let row = store
        .put_user_record(
            "personal_events",
            json!({"title":"One","kind":"event","termId":"2026-3Q","room":"","days":[1],"startTime":"10:00","endTime":"11:00"}),
        )
        .unwrap();
    let untouched = store
        .put_user_record(
            "personal_events",
            json!({"title":"Two","kind":"event","termId":"2026-3Q","room":"","days":[1],"startTime":"10:00","endTime":"11:00"}),
        )
        .unwrap();
    let mut first = row.clone();
    first["title"] = json!("First writer");
    store
        .put_user_record_checked(
            "personal_events",
            first,
            crate::data::WorkspaceChangeSource::UserIntent,
            Some(1),
        )
        .unwrap();
    let mut stale = row;
    stale["title"] = json!("Stale writer");
    let error = store
        .put_user_record_checked(
            "personal_events",
            stale,
            crate::data::WorkspaceChangeSource::UserIntent,
            Some(1),
        )
        .unwrap_err();
    assert!(error.to_string().contains("revision conflict"));
    // Rows are written one at a time: a write never deletes the rows it omits.
    let rows = store.user_rows("personal_events").unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows
        .iter()
        .any(|row| row["id"] == untouched["id"] && row["title"] == "Two"));
    assert!(rows.iter().any(|row| row["title"] == "First writer"));
    let _ = fs::remove_dir_all(store.directory());
}

#[test]
fn unchanged_checked_put_returns_the_stored_revision() {
    let store = store("record-unchanged");
    let row = store
        .put_user_record(
            "personal_events",
            json!({"title":"One","kind":"event","termId":"2026-3Q","room":"","days":[1],"startTime":"10:00","endTime":"11:00"}),
        )
        .unwrap();
    let mut edited = row.clone();
    edited["title"] = json!("Edited");
    let edited = store
        .put_user_record_checked(
            "personal_events",
            edited,
            crate::data::WorkspaceChangeSource::UserIntent,
            Some(1),
        )
        .unwrap();
    assert_eq!(edited["rev"], 2);
    let same = store
        .put_user_record_checked(
            "personal_events",
            edited.clone(),
            crate::data::WorkspaceChangeSource::UserIntent,
            Some(2),
        )
        .unwrap();
    let stored = store.user_rows("personal_events").unwrap()[0].clone();
    assert_eq!(same["rev"], stored["rev"]);
    assert_eq!(same, stored);
    assert_eq!(same["rev"], 2);
    let mut next = same;
    next["title"] = json!("Edited again");
    let next = store
        .put_user_record_checked(
            "personal_events",
            next,
            crate::data::WorkspaceChangeSource::UserIntent,
            Some(2),
        )
        .unwrap();
    assert_eq!(next["rev"], 3);
    assert_eq!(
        store.user_rows("personal_events").unwrap()[0]["title"],
        "Edited again"
    );
    let _ = fs::remove_dir_all(store.directory());
}

fn insert_school_assignment(store: &DataStore) {
    let mut connection = store.test_connection();
    let transaction = connection.transaction().unwrap();
    upsert_row(
        &transaction,
        "assignments",
        &json!({
            "id":"assignment-1", "kind":"assignment", "courseId":"course-1",
            "title":"Work", "details":"", "dueAt":null,
            "sourceKey":"lms:default:assignment:42", "source":{"provider":"lms"},
            "rev":1, "updatedAt":"2026-10-06T00:00:00Z", "updatedBy":"lms"
        }),
        true,
    )
    .unwrap();
    transaction.commit().unwrap();
}

#[test]
fn seeing_a_recent_item_records_its_version_and_drops_entries_past_the_window() {
    let store = store("recent-seen");
    insert_school_assignment(&store);
    let fresh = crate::clock::now().to_rfc3339();
    let mut connection = store.test_connection();
    let transaction = connection.transaction().unwrap();
    upsert_row(
        &transaction,
        "assignments",
        &json!({
            "id":"assignment-2", "kind":"assignment", "courseId":"course-1",
            "title":"Graded", "details":"", "dueAt":null,
            "sourceKey":"lms:default:assignment:43", "source":{"provider":"lms"},
            "rev":1, "updatedAt":fresh, "updatedBy":"lms"
        }),
        true,
    )
    .unwrap();
    transaction.commit().unwrap();
    let service = crate::workspace::WorkspaceService::new(store.clone());
    let mark = |id: &str| {
        service.apply(crate::workspace::WorkspaceIntent::MarkRecentSeen {
            list: crate::schedule::RecentKind::Grade,
            id: id.into(),
        })
    };
    let first = mark("assignment-1").unwrap();
    assert_eq!(
        first.workspace["recentSeen"]["grade:assignment-1"],
        "2026-10-06T00:00:00Z"
    );
    // The first entry is older than the recent window, so it cannot show
    // again and the next mark drops it.
    let second = mark("assignment-2").unwrap();
    assert_eq!(
        second.workspace["recentSeen"],
        json!({"grade:assignment-2": fresh})
    );
    assert!(mark("missing").is_err());
}

/// One internal id per course (`course_keys`). A source first seen without
/// its offering id gets an id of its own; when a later record names that
/// LMS course together with an offering another source already holds, the
/// offering's course absorbs it in the same transaction: its keys, the local
/// records that named it and the schedule overrides keyed on it move over,
/// keeping their revisions, and the old id stays an alias.
#[test]
fn course_identity_is_shared_by_every_provider_and_merges_by_offering() {
    let store = store("course-identity");
    let mut connection = store.test_connection();
    let transaction = connection.transaction().unwrap();
    let early = resolve_course_id(&transaction, "lms", "42", 2026, None).unwrap();
    assert!(Uuid::parse_str(&early).is_ok(), "{early}");
    let record = |table: &str, id: &str, value: Value| {
        upsert_row(
            &transaction,
            table,
            &json!({"id": id, "rev": 3, "updatedAt": "2026-10-01T00:00:00Z", "updatedBy": "device-a"})
                .as_object()
                .unwrap()
                .clone()
                .into_iter()
                .chain(value.as_object().unwrap().clone())
                .collect::<serde_json::Map<_, _>>()
                .into(),
            true,
        )
        .unwrap();
    };
    record(
        "plan_items",
        "plan",
        json!({"kind": "plan-item", "termId": "2026-3Q", "state": "planned", "courseId": early}),
    );
    record(
        "schedule_overrides",
        "mark",
        json!({"targetKey": format!("{early}-weekly-0-2026-10-05"), "targetKind": "course", "mark": "exam", "hidden": false}),
    );
    record(
        "assignments",
        "work",
        json!({"courseId": early, "title": "Work"}),
    );
    let official =
        resolve_course_id(&transaction, "kyomu", "202602440", 2026, Some("202602440")).unwrap();
    assert_ne!(official, early);
    let session = format!("{official}-weekly-0-2026-10-05");
    record(
        "schedule_overrides",
        "deleted-mark",
        json!({"targetKey": session, "targetKind": "course", "mark": "quiz", "hidden": false,
               "deletedAt": "2026-10-02T00:00:00Z", "updatedAt": "2026-10-02T00:00:00Z"}),
    );
    record(
        "schedule_overrides",
        "another-mark",
        json!({"targetKey": format!("{official}-weekly-0-2026-10-12"), "targetKind": "course", "mark": "quiz", "hidden": false}),
    );

    // The LMS course's idnumber now names the offering 教務 already holds.
    let merged = resolve_course_id(&transaction, "lms", "42", 2026, Some("202602440")).unwrap();
    assert_eq!(merged, official);
    for key in ["lms:42", "offering:2026:202602440", "kyomu:2026:202602440"] {
        assert_eq!(
            course_keys::lookup(&transaction, key).unwrap().as_deref(),
            Some(official.as_str()),
            "{key}"
        );
    }
    assert_eq!(
        course_keys::lookup(&transaction, &format!("internal:{early}")).unwrap(),
        Some(official.clone())
    );
    let value = |table: &str, id: &str| -> (Value, i64) {
        transaction
            .query_row(
                &format!("SELECT value, rev FROM {table} WHERE id=?1"),
                [id],
                |row| {
                    Ok((
                        serde_json::from_str(&row.get::<_, String>(0)?).unwrap(),
                        row.get(1)?,
                    ))
                },
            )
            .unwrap()
    };
    let (plan, revision) = value("plan_items", "plan");
    assert_eq!(revision, 3);
    assert_eq!(plan["courseId"], official);
    let (mark, revision) = value("schedule_overrides", "mark");
    assert_eq!(mark["targetKey"], session);
    assert_eq!(mark["mark"], "exam");
    assert_eq!(revision, 3);
    let projected = read_visible_rows(&transaction, "schedule_overrides").unwrap();
    assert_eq!(projected.len(), 2);
    let effective = projected
        .iter()
        .find(|row| row["targetKey"] == session)
        .unwrap();
    assert_eq!(effective["id"], "deleted-mark");
    assert_eq!(effective["deletedAt"], "2026-10-02T00:00:00Z");
    assert!(projected.iter().any(|row| row["id"] == "another-mark"));
    assert_eq!(value("assignments", "work").0["courseId"], official);

    // Resolving known keys again changes nothing and keeps the id.
    assert_eq!(
        resolve_course_id(&transaction, "kyomu", "202602440", 2026, Some("202602440")).unwrap(),
        official
    );
    transaction.commit().unwrap();
    drop(connection);

    // Restoring a version with the old mark must make it effective again,
    // even though the competing id's newer tombstone must still be retained.
    let mut snapshot = store.export_document().unwrap();
    snapshot["tables"]["schedule_overrides"]
        .as_array_mut()
        .unwrap()
        .retain(|row| row["id"] != "deleted-mark");
    store
        .restore_records(&snapshot, crate::data::WorkspaceChangeSource::CloudRestore)
        .unwrap();
    let connection = store.test_connection();
    let projected = read_visible_rows(&connection, "schedule_overrides").unwrap();
    let restored = projected
        .iter()
        .find(|row| row["targetKey"] == session)
        .unwrap();
    assert_eq!(restored["id"], "mark");
    assert!(restored["deletedAt"].is_null());
    assert_eq!(store.user_rows("schedule_overrides").unwrap().len(), 3);

    snapshot["tables"]["schedule_overrides"]
        .as_array_mut()
        .unwrap()
        .retain(|row| row["id"] != "mark");
    store
        .restore_records(&snapshot, crate::data::WorkspaceChangeSource::CloudRestore)
        .unwrap();
    let projected = read_visible_rows(&connection, "schedule_overrides").unwrap();
    let removed = projected
        .iter()
        .find(|row| row["targetKey"] == session)
        .unwrap();
    assert!(removed["deletedAt"].is_string());
    assert!(projected
        .iter()
        .any(|row| row["id"] == "another-mark" && row["deletedAt"].is_null()));
    drop(connection);
    let marked = store
        .put_user_record(
            "schedule_overrides",
            json!({"targetKey": session, "targetKind": "course", "mark": "class", "hidden": false}),
        )
        .unwrap();
    assert_eq!(marked["id"], "mark");
    let _ = fs::remove_dir_all(store.directory());
}

/// Synced copies name courses by external key, never by the internal ids
/// each device mints (`approach/synced-records-use-course-keys`). Another
/// device maps a key it has not seen to a course of its own, which its school
/// data joins under the same key; an id from before course keys reads as the
/// key it was made from; and a copy read back is the copy that was sent.
#[test]
fn synced_copies_name_courses_by_external_key() {
    let a = store("keys-sender");
    let b = store("keys-receiver");
    let mut connection = a.test_connection();
    let transaction = connection.transaction().unwrap();
    let course = resolve_course_id(&transaction, "lms", "42", 2026, Some("202602440")).unwrap();
    transaction.commit().unwrap();
    drop(connection);
    a.put_user_record(
        "plan_items",
        json!({"kind":"plan-item","courseId":course,"termId":"2026-3Q","state":"planned"}),
    )
    .unwrap();
    let mark = a.put_user_record(
        "schedule_overrides",
        json!({"targetKey":format!("{course}-weekly-0-2026-10-05"),"targetKind":"course","mark":"quiz","hidden":false}),
    )
    .unwrap();
    let exam = a.put_user_record(
        "schedule_overrides",
        json!({"targetKey":"published-exam-2026-11-12","targetKind":"exam","room":"W9-101","hidden":false,
               "base":{"date":"2026-11-12","room":"W9-102","term":"2026-3Q","code":"CSC.T101","kind":"exam",
                       "title":"Computing","courseId":course}}),
    )
    .unwrap();
    a.put_user_record(
        "plan_items",
        json!({"id":"legacy","kind":"plan-item","courseId":"2026-202600041","termId":"2026-1Q","state":"planned"}),
    )
    .unwrap();
    let sent = a.export_document().unwrap();
    let plans = sent["tables"]["plan_items"].as_array().unwrap();
    assert!(plans
        .iter()
        .any(|row| row["courseId"] == "offering:2026:202602440"));
    let override_for =
        |rows: &[Value], id: &Value| rows.iter().find(|row| &row["id"] == id).unwrap().clone();
    let sent_overrides = sent["tables"]["schedule_overrides"].as_array().unwrap();
    let synced_mark = override_for(sent_overrides, &mark["id"]);
    assert_eq!(
        synced_mark["targetKey"],
        "offering:2026:202602440-weekly-0-2026-10-05"
    );
    let synced_exam = override_for(sent_overrides, &exam["id"]);
    assert_eq!(synced_exam["targetKey"], exam["targetKey"]);
    assert_eq!(synced_exam["base"]["courseId"], "offering:2026:202602440");

    b.merge_cloud_data(&sent, crate::data::WorkspaceChangeSource::CloudSync)
        .unwrap();
    let mut connection = b.test_connection();
    let transaction = connection.transaction().unwrap();
    let placeholder = course_keys::lookup(&transaction, "offering:2026:202602440")
        .unwrap()
        .unwrap();
    assert_ne!(placeholder, course);
    // The receiver's LMS read names the same offering and lands on that course.
    assert_eq!(
        resolve_course_id(&transaction, "lms", "42", 2026, Some("202602440")).unwrap(),
        placeholder
    );
    let legacy = course_keys::lookup(&transaction, "offering:2026:202600041")
        .unwrap()
        .unwrap();
    transaction.commit().unwrap();
    drop(connection);
    let stored = b.user_rows("schedule_overrides").unwrap();
    let stored_mark = override_for(&stored, &mark["id"]);
    assert_eq!(
        stored_mark["targetKey"],
        format!("{placeholder}-weekly-0-2026-10-05")
    );
    let stored_exam = override_for(&stored, &exam["id"]);
    assert_eq!(stored_exam["base"]["courseId"], placeholder);
    assert!(b
        .user_rows("plan_items")
        .unwrap()
        .iter()
        .any(|row| row["id"] == "legacy" && row["courseId"] == legacy));

    let returned = b.export_document().unwrap();
    for table in ["plan_items", "schedule_overrides"] {
        let rows = |document: &Value| {
            let mut rows = document["tables"][table].as_array().unwrap().clone();
            rows.sort_by_key(|row| row["id"].to_string());
            rows
        };
        let mut expected = rows(&sent);
        for row in &mut expected {
            if row["courseId"] == "2026-202600041" {
                row["courseId"] = "offering:2026:202600041".into();
            }
        }
        assert_eq!(rows(&returned), expected, "{table}");
    }
    let _ = fs::remove_dir_all(a.directory());
    let _ = fs::remove_dir_all(b.directory());
}

/// Courses are merged when a source is written, never when read
/// (`approach/derived-rows-in-write-transaction`). An LMS read merges its
/// course; a catalog download of that course's offering merges it again
/// although no LMS row changed; a write that changes no merged course
/// commits no merged row, so it announces no course change.
#[test]
fn courses_merge_when_any_of_their_sources_is_written() {
    let store = store("merge-on-write");
    let heard = Arc::new(HeardCommits::default());
    store.observe(heard.clone());
    let enrolment: adpt_isct::lms::LmsEnrolment = serde_json::from_value(json!({
        "language":"en",
        "courses":[{"id":99,"idnumber":"202602431","shortname":"CSC.T273[2026]","fullname":"Compilers","coursecategory":3}],
        "timetables":[{"term":"2026-3Q","meetings":{"99":[{"day":2,"periods":[3,4]}]},"unscheduled":[]}]
    }))
    .unwrap();
    let ingest = || {
        store
            .write(Some(WorkspaceChangeSource::SchoolPull), |transaction| {
                crate::lms_ingest::apply_lms_enrolment(transaction, &enrolment, crate::clock::now())
                    .map_err(|error| DataError::from(error.to_string()))
            })
            .unwrap()
    };
    ingest();
    let course = |workspace: &Value| {
        workspace["courses"]
            .as_array()
            .unwrap()
            .iter()
            .find(|course| course["lmsCourseId"] == 99)
            .cloned()
            .unwrap()
    };
    let before = course(&store.load_workspace().unwrap());
    assert_eq!(before["credits"], 0);
    assert_eq!(before["meetings"][0]["periods"], json!([3, 4]));

    store
        .catalog_upsert_offerings(&[json!({
            "id":"202602431", "year":2026, "quarters":["3Q"], "code":"CSC.T273",
            "title":{"en":"Compilers","ja":"コンパイラ"}, "instructors":[],
            "credits":{"lecture":2,"exercise":0,"lab":0}, "instructionLanguage":"en",
            "format":{"kinds":["lecture"]}, "media":{}, "academicUnit":{}, "intensive":false,
            "fetchedAt":{}, "schedule":[],
            "syllabusUrl":"https://syllabus.s.isct.ac.jp/courses/202602431"
        })])
        .unwrap();
    let after = course(&store.load_workspace().unwrap());
    assert_eq!(after["id"], before["id"]);
    assert_eq!(after["credits"], 2.0);
    assert_eq!(after["names"]["title"]["ja"], "コンパイラ");

    // The same enrolment again finds the same course: nothing to announce.
    heard.0.lock().unwrap().clear();
    ingest();
    assert!(
        heard
            .0
            .lock()
            .unwrap()
            .iter()
            .all(|tables| !tables.contains("merged_rows")),
        "{:?}",
        heard.0.lock().unwrap()
    );
    let _ = fs::remove_dir_all(store.directory());
}

#[test]
fn assignment_pin_round_trips_as_a_syncable_overlay() {
    let store = store("pinned-assignment");
    insert_school_assignment(&store);
    let pinned = store
        .put_user_record(
            "assignment_marks",
            json!({"sourceKey":"lms:default:assignment:42","hidden":false,"pinned":true}),
        )
        .unwrap();
    assert_eq!(
        store.load_workspace().unwrap()["assignments"][0]["pinned"],
        true
    );
    let exported: Value = store.export_document().unwrap();
    assert_eq!(exported["tables"]["assignment_marks"][0]["pinned"], true);
    store
        .put_user_record(
            "assignment_marks",
            json!({"id":pinned["id"],"sourceKey":"lms:default:assignment:42","hidden":false,"pinned":false}),
        )
        .unwrap();
    assert_eq!(
        store.load_workspace().unwrap()["assignments"][0]["pinned"],
        false
    );
}

#[test]
fn overlay_survives_school_disappearance_and_reappearance() {
    let store = store("overlay-lifetime");
    insert_school_assignment(&store);
    store
        .put_user_record(
            "assignment_marks",
            json!({
                "sourceKey":"lms:default:assignment:42", "hidden":true
            }),
        )
        .unwrap();
    assert_eq!(
        store.load_workspace().unwrap()["assignments"][0]["hidden"],
        true
    );

    let commit = |sql: &str| {
        store
            .write::<_, DataError>(None, |transaction| Ok(transaction.execute_batch(sql)?))
            .unwrap();
    };
    commit("UPDATE assignments SET missing_since='2026-10-07T00:00:00Z',value=json_set(value,'$.missingSince','2026-10-07T00:00:00Z') WHERE id='assignment-1'");
    assert_eq!(
        store.load_workspace().unwrap()["assignments"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    assert_eq!(store.user_rows("assignment_marks").unwrap().len(), 1);

    commit("UPDATE assignments SET missing_since=NULL,value=json_remove(value,'$.missingSince') WHERE id='assignment-1'");
    assert_eq!(
        store.load_workspace().unwrap()["assignments"][0]["hidden"],
        true
    );
    let _ = fs::remove_dir_all(store.directory());
}

#[test]
fn local_backup_contains_user_data_overlays_and_notes_but_no_school_cache() {
    let store = store("backup-boundary");
    insert_school_assignment(&store);
    store
        .put_user_record(
            "personal_events",
            json!({
                "title":"Study", "kind":"event", "termId":"2026-3Q", "room":"",
                "days":[1], "startTime":"10:00", "endTime":"11:00"
            }),
        )
        .unwrap();
    store
        .put_user_record(
            "assignment_marks",
            json!({
                "sourceKey":"lms:default:assignment:42", "hidden":true
            }),
        )
        .unwrap();
    // An older build kept a subscription's last fetch on its row; that is
    // this device's, so neither a backup nor the next edit carries it.
    store
        .put_user_record(
            "subscriptions",
            json!({"kind":"calendar","url":"https://example.org/index.json","enabled":true}),
        )
        .unwrap();
    store
        .write::<_, DataError>(None, |transaction| {
            Ok(transaction.execute_batch(
                "UPDATE subscriptions SET value=json_set(value,'$.fetchedAt','2026-01-01T00:00:00Z','$.lastError','offline')",
            )?)
        })
        .unwrap();
    let document = store.export_document().unwrap();
    let subscription = &document["tables"]["subscriptions"][0];
    assert_eq!(subscription["url"], "https://example.org/index.json");
    for retired in ["fetchedAt", "lastError"] {
        assert!(subscription.get(retired).is_none(), "{retired}");
    }
    assert_eq!(document["schemaVersion"], 8);
    assert!(document.get("localNotes").is_none());
    assert!(document.pointer("/tables/assignments").is_none());
    assert!(document.pointer("/tables/lms_items").is_none());
    assert_eq!(
        document["tables"]["personal_events"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        document["tables"]["assignment_marks"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let _ = fs::remove_dir_all(store.directory());
}

#[test]
fn invalid_study_history_rolls_back_restore_and_cloud_replacement() {
    let store = store("cloud-study-history");
    store
        .put_user_record(
            "personal_events",
            json!({
                "title":"Keep me", "kind":"event", "termId":"2026-3Q", "room":"",
                "days":[1], "startTime":"10:00", "endTime":"11:00"
            }),
        )
        .unwrap();
    let before = store.load_workspace().unwrap();
    let backup = store.export_document().unwrap();
    // Restoring a backup and merging a cloud copy must each leave the store
    // as it was when the history is invalid.
    for invalid in [
        Value::Null,
        json!({"admittedTerm":"2026-1Q"}),
        json!([{
            "stage":"undergraduate", "entryKind":"regular", "entryGrade":1,
            "admittedTerm":"2026-spring"
        }]),
        json!([
            {"stage":"undergraduate", "entryKind":"regular", "entryGrade":1,
             "admittedTerm":"2026-1Q"},
            {"stage":"master", "entryKind":"regular", "entryGrade":1,
             "admittedTerm":"2026-1Q"}
        ]),
    ] {
        let mut remote = backup.clone();
        let profile = remote["tables"]["settings"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|row| row["key"] == "academicProfile")
            .unwrap();
        profile["value"]["studyEnrollments"] = invalid;
        assert!(matches!(
            store.merge_cloud_data(&remote, crate::data::WorkspaceChangeSource::CloudSync),
            Err(DataError::InvalidInput(_))
        ));
        assert!(matches!(
            store.restore_records(&remote, crate::data::WorkspaceChangeSource::CloudRestore),
            Err(DataError::InvalidInput(_))
        ));
        let after = store.load_workspace().unwrap();
        assert_eq!(after["academicProfile"], before["academicProfile"]);
        assert_eq!(after["events"], before["events"]);
    }
    let _ = fs::remove_dir_all(store.directory());
}

#[test]
fn legacy_backup_without_study_history_still_restores() {
    let source = store("legacy-study-source");
    source
        .put_workspace_setting(
            "academicProfile",
            json!({"name":"Legacy","admissionYear":2024,"gradePath":[],"years":[]}),
        )
        .unwrap();
    let document = parse_import(&source.export_document().unwrap().to_string()).unwrap();
    let target = store("legacy-study-target");
    target
        .merge_cloud_data(&document, crate::data::WorkspaceChangeSource::CloudSync)
        .unwrap();
    let restored = target.load_workspace().unwrap();
    assert_eq!(restored["academicProfile"]["name"], "Legacy");
    assert!(restored["academicProfile"]
        .get("studyEnrollments")
        .is_none());
    let _ = fs::remove_dir_all(source.directory());
    let _ = fs::remove_dir_all(target.directory());
}

#[test]
fn backup_from_another_schema_is_rejected_by_its_version() {
    let store = store("backup-schema");
    let mut document: Value = store.export_document().unwrap();
    document["schemaVersion"] = json!(5);
    // Older backups also carried localNotes in a different shape.
    document["localNotes"] = json!({ "notes": [] });
    assert_eq!(
        parse_import(&document.to_string()).unwrap_err().to_string(),
        "the backup uses schema version 5; this app reads version 8"
    );
    // The format before it is refused the same way (no reader for it).
    document["schemaVersion"] = json!(7);
    assert!(parse_import(&document.to_string()).is_err());
    let _ = fs::remove_dir_all(store.directory());
}

#[derive(Default)]
struct HeardCommits(std::sync::Mutex<Vec<std::collections::BTreeSet<String>>>);

impl CommitObserver for HeardCommits {
    fn committed(
        &self,
        _source: WorkspaceChangeSource,
        _seq: u64,
        tables: &std::collections::BTreeSet<String>,
    ) {
        self.0.lock().unwrap().push(tables.clone());
    }
}

/// Each commit reports the tables it changed, in both files, by the names
/// SQL uses: a table emptied without `WHERE` counts, an FTS index reports its
/// virtual table rather than its shadow tables, and a commit that changed
/// nothing is not reported.
#[test]
fn commits_report_the_tables_they_changed() {
    let store = store("changed-tables");
    let heard = Arc::new(HeardCommits::default());
    store.observe(heard.clone());
    let write = |sql: &str| {
        store
            .write(Some(WorkspaceChangeSource::SchoolPull), |transaction| {
                transaction.execute_batch(sql).map_err(DataError::from)
            })
            .unwrap()
    };
    write(
        "INSERT INTO offerings_fts(offering_id,code,title_ja,title_en,instructors_ja,instructors_en)
           VALUES('2026-202601234','MTH.A201','線形代数学第一','Linear Algebra I','','');
         INSERT INTO course_keys VALUES('lms:42','2026-lms-42','2026-10-01T00:00:00Z');",
    );
    write("DELETE FROM course_keys");
    write("DELETE FROM course_keys");

    let names = |tables: &[&str]| -> std::collections::BTreeSet<String> {
        tables.iter().map(|table| (*table).to_string()).collect()
    };
    assert_eq!(
        *heard.0.lock().unwrap(),
        vec![
            names(&["course_keys", "offerings_fts"]),
            names(&["course_keys"]),
        ]
    );
    let _ = fs::remove_dir_all(store.directory());
}

/// Freshness lives in sync.db, so a sync commit that only records it reaches
/// the views that read it and leaves every other view as cached: the same
/// workspace and revision. A commit to a table the view read
/// reads it again; a commit to one it did not leaves it. Only a view that
/// names `exams` reads the exam timetable and follows its commits.
#[test]
fn a_freshness_commit_refreshes_only_the_views_that_read_it() {
    use crate::sync_state::{Commit, Dataset, Key, Outcome};
    let store = store("sync-records");
    let records: BTreeSet<&'static str> = ["grades"].into_iter().collect();
    let freshness: BTreeSet<&'static str> = ["freshness", "pageAvailability"].into_iter().collect();
    let (workspace, _, revision) = store.view(&records).unwrap();
    store
        .write(Some(WorkspaceChangeSource::SchoolPull), |transaction| {
            let commit = Commit {
                validator: None,
                outcome: Outcome::Complete,
                message: None,
            };
            crate::sync_state::commit(
                transaction,
                &Key::new(Dataset::KyomuPage, "grades"),
                commit,
                crate::clock::now(),
            )
        })
        .unwrap();

    let (refreshed, _, refreshed_revision) = store.view(&records).unwrap();
    assert!(Arc::ptr_eq(&workspace, &refreshed));
    assert_eq!(refreshed_revision, revision);
    let (synced, _, _) = store.view(&freshness).unwrap();
    assert!(synced["freshness"].get("kyomu.page/grades").is_some());
    assert_eq!(
        synced["pageAvailability"]["kyomu:grades"]["state"],
        "available"
    );

    store
        .write(Some(WorkspaceChangeSource::SchoolPull), |transaction| {
            transaction
                .execute_batch(
                    "INSERT INTO grades(id,value,hash,updated_at,updated_by,rev)
                       VALUES('grade:1','{\"id\":\"grade:1\"}','hash','2026-10-01T00:00:00Z','kyomu',1);",
                )
                .map_err(DataError::from)
        })
        .unwrap();
    let (rebuilt, _, _) = store.view(&records).unwrap();
    assert!(!Arc::ptr_eq(&refreshed, &rebuilt));
    assert_eq!(rebuilt["grades"].as_array().map(Vec::len), Some(1));

    let row = |table: &str, id: &str, value: &str| {
        format!(
            "INSERT INTO {table}(id,value,hash,updated_at,updated_by,rev)
               VALUES('{id}','{value}','hash','2026-10-01T00:00:00Z','kyomu',1);"
        )
    };
    let commit = |sql: String| {
        store
            .write::<_, DataError>(None, |transaction| Ok(transaction.execute_batch(&sql)?))
            .unwrap();
    };
    commit(row("gpa_by_term", "gpa:1", "{\"id\":\"gpa:1\"}"));
    let (kept, _, _) = store.view(&records).unwrap();
    assert!(Arc::ptr_eq(&rebuilt, &kept));
    let with_exams: BTreeSet<&'static str> = ["grades", "exams"].into_iter().collect();
    let (_, school, _) = store.view(&with_exams).unwrap();
    commit(row(
        "exams",
        "exam:1",
        r#"{"id":"exam:1","academicYear":2026,"level":"undergraduate","quarter":"1Q","courseCode":"CSC.T241","date":"2026-04-13","label":{"ja":"試験"},"periods":[3,4],"room":{"ja":"W9-101"},"rooms":[],"status":"scheduled","sourceIds":["notice"],"sourcePages":[1],"rev":1,"updatedAt":"2026-10-01T00:00:00Z","updatedBy":"kyomu"}"#,
    ));
    let (after, _, _) = store.view(&records).unwrap();
    assert!(Arc::ptr_eq(&kept, &after));
    let (_, after_exam, _) = store.view(&with_exams).unwrap();
    assert!(!Arc::ptr_eq(&school.exams, &after_exam.exams));

    // With no calendar boundary, the cached current term follows the selection.
    crate::workspace::WorkspaceService::new(store.clone())
        .mutate_commit(crate::workspace::WorkspaceIntent::SelectTerm {
            term_id: "2099-3Q".into(),
        })
        .unwrap();
    assert_eq!(store.view(&records).unwrap().0["currentTerm"], "2099-3Q");

    // A reset drops every table, which no update hook reports.
    store.rebuild_cache().unwrap();
    let (reset, _, _) = store.view(&records).unwrap();
    assert_eq!(reset["grades"].as_array().map(Vec::len), Some(0));
    let _ = fs::remove_dir_all(store.directory());
}

/// Versions move just after a commit lands. A view read in that gap holds the
/// new rows under the old sequence: it must be read once more, never kept as
/// if it were older than it is, and a view cached before the commit must not
/// outlive the move.
#[test]
fn a_view_read_as_a_commit_lands_is_read_again_once_the_versions_move() {
    let store = store("version-gap");
    let grades: BTreeSet<&'static str> = ["grades"].into_iter().collect();
    let wider: BTreeSet<&'static str> = ["grades", "lmsCourses"].into_iter().collect();
    let (before, _, _) = store.view(&grades).unwrap();
    let (_, tables) = connection::commit_on::<_, DataError>(
        &mut store.connections.writer(),
        |transaction| {
            Ok(transaction.execute_batch(
                "INSERT INTO grades(id,value,hash,updated_at,updated_by,rev)
                   VALUES('grade:1','{\"id\":\"grade:1\"}','hash','2026-10-01T00:00:00Z','kyomu',1);",
            )?)
        },
    )
    .unwrap();

    let (in_gap, _, _) = store.view(&wider).unwrap();
    assert_eq!(in_gap["grades"].as_array().map(Vec::len), Some(1));
    store.committed_tables(&tables);

    let (again, _, _) = store.view(&wider).unwrap();
    assert!(!Arc::ptr_eq(&in_gap, &again));
    let (after, _, _) = store.view(&grades).unwrap();
    assert!(!Arc::ptr_eq(&before, &after));
    assert_eq!(after["grades"].as_array().map(Vec::len), Some(1));
    let _ = fs::remove_dir_all(store.directory());
}
