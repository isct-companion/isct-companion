use app_jobs::cleanup;
use app_local::{
    backup::BackupService,
    store::{DataStore, WorkspaceChangeSource},
    test_support::backup::Fixture,
};
use app_rules::merge::cloud;
use serde_json::{json, Value};

/// A settings edit without a form.
fn change_settings(store: &DataStore, edited: Value) {
    crate::workspace::WorkspaceService::new(store.clone())
        .commit(crate::workspace::WorkspaceIntent::UpdateSettings { shown: None, edited })
        .unwrap();
}

#[test]
fn opening_an_old_store_fills_missing_preferences_without_replacing_edits() {
    let root = crate::test_support::folder("core-legacy-preferences");
    let (original, _) = DataStore::initialize_dir(root.clone()).unwrap();
    let legacy = json!({
        "theme": "moss", "notifications": {"classes": false, "classLeadMinutes": 25},
        "customization": {"background": "", "hooks": [], "sites": {
            "portal": {"css": "", "js": "", "enabled": false},
            "lms": {"css": "a {}", "js": "", "enabled": true},
            "syllabus": {"css": "", "js": "", "enabled": false}
        }}
    });
    original
        .test_connection()
        .execute(
            "INSERT INTO settings (key, value, hash, updated_at, updated_by, rev, source)
             VALUES ('userPreferences', ?1, 'old', '2026-10-01T00:00:00Z', 'old-device', 30, 'user')",
            [legacy.to_string()],
        )
        .unwrap();
    change_settings(&original, json!({"theme": "warm"}));
    drop(original);

    let (store, _) = DataStore::initialize_dir(root.clone()).unwrap();
    let settings = &store.load_workspace().unwrap()["settings"];
    assert_eq!(settings["theme"], "warm");
    assert_eq!(settings["notifications"]["classes"], false);
    assert_eq!(settings["notifications"]["exams"], false);
    assert_eq!(settings["notifications"]["examLeadMinutes"], 25);
    let original_value: String = store
        .test_connection()
        .query_row("SELECT value FROM settings WHERE key='userPreferences'", [], |row| row.get(0))
        .unwrap();
    assert_eq!(serde_json::from_str::<Value>(&original_value).unwrap(), legacy);
    let first = BackupService::new(store).snapshot().unwrap();
    let (store, _) = DataStore::initialize_dir(root.clone()).unwrap();
    assert_eq!(BackupService::new(store.clone()).snapshot().unwrap()["tables"], first["tables"]);

    // Its site styles had another shape. Neither they nor one another build
    // synced like that keep the settings from being read and saved.
    let style = |store: &DataStore| {
        store.load_workspace().unwrap()["settings"]["customization"]["sites"]["lms"]["css"].clone()
    };
    assert_eq!(style(&store), json!({"text": "", "base": ""}));
    let mut synced = first;
    synced["tables"]["settings"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "key": "preference.siteStyle.lms.css", "value": "", "rev": 1, "source": "user",
            "updatedAt": "2026-10-01T00:00:00Z", "updatedBy": "old-device"
        }));
    BackupService::new(store.clone())
        .apply(&synced, WorkspaceChangeSource::CloudSync)
        .unwrap();
    change_settings(&store, json!({"theme": "mist"}));
    assert_eq!(store.load_workspace().unwrap()["settings"]["theme"], "mist");
    // The save put the row right, for the devices it syncs to.
    let saved = BackupService::new(store).snapshot().unwrap();
    let row = saved["tables"]["settings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["key"] == "preference.siteStyle.lms.css")
        .unwrap()
        .clone();
    assert_eq!(row["value"], json!({"text": "", "base": ""}));
}

/// A restore is the newest edit: it wins over the deletion and the addition
/// it undoes, on this device and on one that merges it, while that device's
/// own offline edit to another record survives.
#[test]
fn restore_rewrites_old_records_as_new_edits_that_other_devices_merge() {
    let laptop = Fixture::default();
    let kept = laptop.add_event("kept");
    let deleted = laptop.add_event("deleted by mistake");
    // A correction to an exam, of which a later edit renames it only.
    let exam = |title: &str| {
        json!({"id": "exam", "targetKey": "exam:calculus", "targetKind": "exam", "room": "W9-202", "title": title, "hidden": false,
            "base": {"date": "2026-11-12", "startTime": "10:45", "endTime": "12:25", "room": "W9-101", "term": "2026-3Q", "code": "MTH.A201", "kind": "exam", "title": "Calculus", "courseId": null}})
    };
    laptop
        .store
        .put_user_record("schedule_overrides", exam("Calculus"))
        .unwrap();
    // Page styles, as the line merge reads them: the same text over another
    // copy of the app's style, or a line that differs by a comment only,
    // keeps other lines from the app's later look. Other line breaks are
    // the same lines.
    let style = |site: &str, part: &str, text: &str, base: &str| {
        change_settings(
            &laptop.store,
            json!({"customization": {"sites": {site: {part: {"text": text, "base": base}}}}}),
        );
    };
    style("lms", "css", "a{border-radius:17px}", "a{border-radius:8px}");
    style(
        "syllabus",
        "css",
        "a{border-radius:17px} /* mine */\n",
        "a{border-radius:17px}\n",
    );
    style("lms", "js", "a();\nb();", "");
    // A draft sat in on, which is only weighed later.
    let draft = |state: &str| json!({"id": "draft", "kind": "plan-item", "termId": "2026-3Q", "offeringId": "202600001", "state": state});
    laptop
        .store
        .put_user_record("plan_items", draft("attending"))
        .unwrap();
    let old = laptop.backup.snapshot().unwrap();
    laptop
        .store
        .delete_user_record("personal_events", &deleted)
        .unwrap();
    laptop.add_event("added after");
    // A preference never changed has no record in the old copy.
    change_settings(&laptop.store, json!({"notifications": {"exams": false}}));
    let exam_reminders = |fixture: &Fixture| {
        fixture.store.load_workspace().unwrap()["settings"]["notifications"]["exams"].clone()
    };
    let phone = Fixture::default();
    phone.sync_in(&laptop.backup.snapshot().unwrap());
    phone.add_event("offline on the phone");

    // A mark that is off again shows nothing, and a course counts once
    // however many records describe it.
    let put = |table, row| laptop.store.put_user_record(table, row).unwrap();
    put("assignment_marks", json!({"id": "off", "sourceKey": "lms:1", "hidden": false}));
    put(
        "course_overrides",
        json!({"id": "color", "sourceKey": "c1", "courseId": "c1", "color": "#123456", "title": "Mine"}),
    );
    put(
        "assignment_marks",
        json!({"id": "pin", "sourceKey": "lms:2", "hidden": false, "pinned": true}),
    );
    put("schedule_overrides", exam("Calculus retake"));
    put("plan_items", draft("candidate"));
    style("lms", "css", "a{border-radius:17px}", "a{border-radius:17px}");
    style("syllabus", "css", "a{border-radius:17px}\n", "a{border-radius:17px}\n");
    style("lms", "js", "a();\r\nb();", "");
    // Another weekday at the same hours is another time.
    put(
        "personal_events",
        json!({"id": kept, "title": "kept", "kind": "event", "termId": "2026-3Q", "room": "", "days": [2], "startTime": "10:00", "endTime": "11:00"}),
    );
    let head = laptop.backup.snapshot().unwrap();
    let preview = || laptop.backup.preview(&old, &head).unwrap();
    let text = |text: &str| json!({"kind": "text", "text": text});
    let label = |key: &str| json!({"kind": "label", "key": key});
    let sections = serde_json::to_value(preview()).unwrap()["sections"].clone();
    let effects = sections
        .as_array()
        .unwrap()
        .iter()
        .map(|section| &section["effect"]);
    assert_eq!(effects.collect::<Vec<_>>(), ["returned", "changed", "removed"]);
    for (section, title) in [(0, "deleted by mistake"), (2, "added after")] {
        let items = &sections[section]["items"];
        assert_eq!(items.as_array().unwrap().len(), 1, "{sections}");
        assert_eq!(items[0]["category"], label("restorePreview.kind.events"));
        assert_eq!(items[0]["name"], text(title));
    }
    assert_eq!(
        sections[1]["items"],
        json!([
            {
                "category": label("restorePreview.kind.courses"),
                "name": label("restorePreview.unknownCourse"),
                "detail": null,
                "fields": [
                    {"name": label("restorePreview.field.color"), "before": [{"kind": "color", "color": "#123456"}], "after": []},
                    {"name": label("restorePreview.field.title"), "before": [text("Mine")], "after": []},
                ],
            },
            {
                "category": label("restorePreview.kind.plans"),
                "name": text("202600001"),
                "detail": text("2026-3Q"),
                "fields": [{
                    "name": null,
                    "before": [label("restorePreview.candidate")],
                    "after": [label("restorePreview.attending")],
                }],
            },
            {
                "category": label("restorePreview.kind.events"),
                "name": text("kept"),
                "detail": text("2026-3Q"),
                "fields": [{
                    "name": label("restorePreview.field.when"),
                    "before": [label("restorePreview.weekday.2"), text("10:00–11:00")],
                    "after": [label("restorePreview.weekday.1"), text("10:00–11:00")],
                }],
            },
            {
                "category": label("restorePreview.kind.timetable"),
                "name": text("Calculus"),
                "detail": {"kind": "date", "date": "2026-11-12"},
                "fields": [{
                    "name": null,
                    "before": [text("10:45–12:25"), text("W9-202"), text("Calculus retake")],
                    "after": [text("10:45–12:25"), text("W9-202")],
                }],
            },
            {
                "category": label("restorePreview.kind.assignments"),
                "name": label("restorePreview.unknownAssignment"),
                "detail": null,
                "fields": [{
                    "name": null,
                    "before": [label("restorePreview.pinned")],
                    "after": [label("restorePreview.unmarked")],
                }],
            },
            {
                "category": label("restorePreview.kind.settings"),
                "name": label("settings.notification.examReminders"),
                "detail": null,
                "fields": [{
                    "name": null,
                    "before": [label("settings.main.off")],
                    "after": [label("settings.extensions.on")],
                }],
            },
            {
                "category": label("restorePreview.kind.settings"),
                "name": label("settings.siteStyles.title"),
                "detail": label("web.site.scienceLms"),
                "fields": [{"name": label("restorePreview.css"), "before": [], "after": []}],
            },
            {
                "category": label("restorePreview.kind.settings"),
                "name": label("settings.siteStyles.title"),
                "detail": label("restorePreview.syllabus"),
                "fields": [{"name": label("restorePreview.css"), "before": [], "after": []}],
            },
        ])
    );
    assert_eq!(laptop.backup.snapshot().unwrap()["tables"], head["tables"]);

    laptop
        .backup
        .restore(&old, WorkspaceChangeSource::CloudRestore)
        .unwrap();
    assert_eq!(preview(), app_local::store::RestoreChanges::default(), "it did what it said");
    assert_eq!(laptop.events(), ["deleted by mistake", "kept"]);
    assert_eq!(exam_reminders(&laptop), true);
    let restored = laptop.backup.snapshot().unwrap();
    // Restoring the same copy again changes nothing.
    laptop
        .backup
        .restore(&old, WorkspaceChangeSource::CloudRestore)
        .unwrap();
    assert_eq!(
        cloud::version(&laptop.backup.snapshot().unwrap()).unwrap(),
        cloud::version(&restored).unwrap()
    );

    phone.sync_in(&restored);
    assert_eq!(phone.events(), ["deleted by mistake", "kept", "offline on the phone"]);
    assert_eq!(exam_reminders(&phone), true);
    // The old copy arriving late cannot undo the restore.
    phone.sync_in(&old);
    assert_eq!(phone.events(), ["deleted by mistake", "kept", "offline on the phone"]);
}

/// A pass of daily maintenance leaves a copy of the user tables outside the
/// store, in the format Settings imports, without the school caches.
#[test]
fn daily_maintenance_keeps_an_importable_copy_of_the_user_tables() {
    let fixture = Fixture::default();
    fixture.add_event("kept outside the store");
    app_local::test_support::seed(&fixture.store, "lms_courses", &json!({"id":"lms-course:42"}));
    cleanup::Maintenance::new(fixture.store.clone(), Vec::new())
        .pass(app_infra::clock::now())
        .unwrap();
    let path = fixture
        .store
        .paths()
        .local(cleanup::USER_SNAPSHOT_DIR)
        .join("workspace-latest.json");
    let document =
        app_rules::workspace::backup::parse_import(&std::fs::read_to_string(path).unwrap())
            .unwrap();
    assert_eq!(document["tables"]["personal_events"][0]["title"], "kept outside the store");
    assert!(document["tables"].get("lms_courses").is_none());
}

/// A copy restored on a device that never saw the cleared item keeps it
/// cleared against an older copy arriving later.
#[test]
fn a_restored_clear_holds_on_a_device_that_never_saw_the_item() {
    let laptop = Fixture::default();
    let mut row = json!({"id": "o", "sourceKey": "c1", "courseId": "c1", "color": "#123456", "extraClasses": ["2026-05-01"]});
    laptop
        .store
        .put_user_record("course_overrides", row.clone())
        .unwrap();
    let with = laptop.backup.snapshot().unwrap();
    row["extraClasses"] = json!([]);
    laptop
        .store
        .put_user_record("course_overrides", row)
        .unwrap();
    let without = laptop.backup.snapshot().unwrap();
    let phone = Fixture::default();
    phone
        .backup
        .restore(&without, WorkspaceChangeSource::CloudRestore)
        .unwrap();
    phone.sync_in(&with);
    let rows = phone.store.user_rows("course_overrides").unwrap();
    assert!(!rows[0]["extraClasses"].to_string().contains("2026-05-01"), "{rows:?}");
    // Restoring it again changes nothing.
    let version = || cloud::version(&phone.backup.snapshot().unwrap()).unwrap();
    let restore = || {
        phone
            .backup
            .restore(&without, WorkspaceChangeSource::CloudRestore)
            .unwrap()
    };
    restore();
    let once = version();
    restore();
    assert_eq!(version(), once);
}
