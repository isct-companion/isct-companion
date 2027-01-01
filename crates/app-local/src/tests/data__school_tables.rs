use super::*;
use crate::store::versioned::{put_read_row, Origin};
use crate::test_support::{completed, data, key_state, row};
use app_rules::freshness::Key;

/// Rows of each table as the readers of their pages and files give them, every
/// field and every `null` in them, with what the store adds.
fn samples() -> Vec<(&'static str, Value)> {
    let mut rows = kyomu_samples();
    rows.extend(reference_samples());
    rows.extend(lms_samples());
    rows
}

/// What the LMS's enrolment list, course pages and assignments give.
fn lms_samples() -> Vec<(&'static str, Value)> {
    let lms = |id: &str, key: &str, fields: Value| {
        let mut row = json!({"id":id,"rev":2,"updatedAt":"2026-10-02T00:00:00+00:00",
            "updatedBy":"lms","source":{"provider":"lms"},
            "sourceKey":format!("lms:default:{key}"),"lastSeenAt":"2026-10-02T00:00:00+00:00"});
        let object = row.as_object_mut().unwrap();
        object.extend(fields.as_object().unwrap().clone());
        row
    };
    let page = "https://lms.s.isct.ac.jp/2025/course/view.php?id=99";
    vec![
        (
            "lms_courses",
            lms(
                "lms-course:99",
                "course:99",
                json!({"lmsId":99,"offeringId":"202602431","shortname":"CSC.T273[2026]",
                    "title":{"ja":"コンパイラ","en":"Compilers"},"year":2026,"quarters":["3Q"],
                    "url":page,"hidden":true,
                    "timetables":{"2026-3Q":[{"day":2,"periods":[3,4]}],"2026-4Q":null,"2026-1Q":[]},
                    "sections":[{"id":7,"number":1,"title":"第1回","visible":true,
                        "anchor":"section-1","bodyHtml":"<p>Intro</p>"},{"id":8,"title":"第2回"}]}),
            ),
        ),
        (
            "lms_courses",
            lms(
                "lms-course:100",
                "course:100",
                json!({"lmsId":100,"offeringId":null,"shortname":"Library","title":{"en":"Library"},
                    "year":null,"quarters":[],"url":page,"hidden":false,"timetables":{},"sections":[]}),
            ),
        ),
        (
            "lms_items",
            lms(
                "lms-item:11",
                "material:11",
                json!({"kind":"material","courseId":"c","cmid":11,"lmsCourseId":99,"sectionNumber":1,
                    "sectionId":7,"bodyHtml":"<p>News</p>","resourceUrl":"https://lms.s.isct.ac.jp/f",
                    "folderFiles":[{"name":"a.pdf","url":"https://lms.s.isct.ac.jp/a.pdf"}],
                    "sectionTitle":"第1回","module":"forum","name":"News","session":1,"title":"News",
                    "type":"link","url":"https://lms.s.isct.ac.jp/2025/mod/forum/view.php?id=11",
                    "modified":1790812800,"visible":true,"newAt":"2026-10-01T00:00:00+00:00",
                    "forumPosts":[{"id":"1","title":"Room","sourceUrl":"https://lms.s.isct.ac.jp/d",
                        "postedAt":null,"bodyHtml":"<p>W9</p>"}]}),
            ),
        ),
        (
            "lms_items",
            lms(
                "lms-item:12",
                "material:12",
                json!({"kind":"material","courseId":"c","cmid":12,"lmsCourseId":99,"sectionNumber":0,
                    "sectionId":null,"bodyHtml":null,"resourceUrl":null,"folderFiles":null,
                    "sectionTitle":"","module":"label","name":"","session":0,"title":"","type":"link",
                    "url":"","modified":null,"visible":false}),
            ),
        ),
        (
            "assignments",
            lms(
                "lms-assignment:13",
                "assignment:13",
                json!({"kind":"assignment","courseId":"c","lmsCmid":13,"lmsCourseId":99,
                    "title":"Report","details":"","sourceUrl":"https://lms.s.isct.ac.jp/13",
                    "dueAt":"2026-10-20T14:59:00+00:00","submission":"graded","grade":"8 / 10",
                    "gradedAt":"2026-10-25T00:00:00+00:00","stateRead":true,
                    "acceptsSubmission":false,"takesFiles":true}),
            ),
        ),
        (
            "assignments",
            lms(
                "lms-assignment:14",
                "assignment:14",
                json!({"kind":"assignment","courseId":"c","lmsCmid":14,"lmsCourseId":99,
                    "title":"Quiz","details":"","sourceUrl":"","dueAt":null,"submission":"unknown"}),
            ),
        ),
    ]
}

/// What Isct-Data's files give, as their feeds write it.
fn reference_samples() -> Vec<(&'static str, Value)> {
    let stored = |table: &str, id: &str, fields: Value| {
        let mut row = json!({"id":id,"rev":2,"updatedAt":"2026-10-02T00:00:00+00:00",
            "updatedBy":"subscription","source":{"provider":"subscription","hash":"abc"},
            "sourceKey":format!("reference:{table}:{id}"),
            "lastSeenAt":"2026-10-02T00:00:00+00:00"});
        let object = row.as_object_mut().unwrap();
        object.extend(fields.as_object().unwrap().clone());
        row
    };
    let guide = json!({"category":{"ja":"専門科目"},"level":200,"code":"CSC.T241",
        "codeAlias":["MCS.T241"],"group":"A","mark":"required","title":{"ja":"計算","en":"Computing"},
        "credits":{"lecture":2,"exercise":0.5,"lab":0},"competencies":[1,3],"content":["計算機"],
        "note":"隔年","sourcePages":[12],"sourceKind":"table"});
    let mut recommended = guide.clone();
    recommended.as_object_mut().unwrap().extend(
        json!({"admissionYear":2025,"departmentId":"csc","position":7,
            "provenance":{"source":[{"title":"Guide","url":"https://example.org/g"}],
                "guidePdf":"https://example.org/csc.pdf"}})
        .as_object()
        .unwrap()
        .clone(),
    );
    let notice = json!({"id":"notice","title":"Notice","url":"https://example.org/n",
        "landingPageUrl":"https://example.org","publishedAt":"2026-04-01",
        "retrievedAt":"2026-04-02","sha256":"00"});
    let offering = |id: &str, fields: Value| {
        let mut row = json!({"id":id,"rev":1,"updatedAt":"2026-10-02T00:00:00.000Z",
            "updatedBy":"catalog","lastSeenAt":"2026-10-02T00:00:00.000Z",
            "quarters":["3Q","4Q"],"code":"CSC.T241","title":{"ja":"計算","en":"Computing"},
            "instructors":[{"ja":"佐藤","en":"Sato"},{"ja":"鈴木"}],
            "credits":{"lecture":2,"exercise":0.5,"lab":0},"instructionLanguage":"ja",
            "syllabusUrl":"https://syllabus.s.isct.ac.jp/ja/courses/202602433"});
        let object = row.as_object_mut().unwrap();
        object.extend(fields.as_object().unwrap().clone());
        ("offerings", row)
    };
    vec![
        offering(
            "202602433",
            json!({"year":2026,"class":"A","unitCode":"0-904-342000-0-0",
                "units":["0-904-342000-0-0"],"format":{"kinds":["lecture"],"delivery":"face-to-face"},
                "intensive":true,"syllabusWritten":false,"catalogFile":"undergraduate-4",
                "sourceKey":"reference:courses:2026:202602433","schedule":[
                    {"kind":"weekly","day":2,"periods":[3,4],"room":{"ja":"W9-101"}},
                    {"kind":"weekly","day":5,"periods":[1,2]},
                    {"kind":"intensive","periods":[1,4],"room":{"ja":"W935"}},
                    {"kind":"seminar","label":"講究等"},{"kind":"registration-only"},
                    {"kind":"tba","label":"調整中","room":{"ja":"W8E"}}]}),
        ),
        // As a version before Isct-Data's catalog read it from 教務, but for
        // `kyomu`, which no version reads any more.
        offering(
            "202502433",
            json!({"year":2025,"format":{"kinds":["lecture"]},"intensive":false,
                "sourceKey":"kyomu:2025:offering:CSC.T241","schedule":[
                    {"kind":"on-demand","room":{"ja":""}}]}),
        ),
        (
            "academic_calendar",
            stored(
                "academic_calendar",
                "calendar:2026:quarter-start:3Q",
                json!({"academicYear":2026,"date":"2026-10-01","type":"quarter-start","quarter":"3Q",
                    "label":{"ja":"3Q 開始","en":"3Q starts"},
                    "provenance":{"source":[{"title":"Calendar","url":"https://example.org/c"}]},
                    "teachingRanges":[{"start":"2026-10-01","end":"2026-11-25"}],
                    "examRanges":[{"start":"2026-11-26","end":"2026-12-02"}]}),
            ),
        ),
        (
            "academic_calendar",
            stored(
                "academic_calendar",
                "calendar:2026:day:2026-10-13",
                json!({"academicYear":2026,"date":"2026-10-13","type":"replacement",
                    "replacementDay":1,"label":{"ja":"月曜の授業"},"provenance":{"source":[]}}),
            ),
        ),
        (
            "departments",
            stored(
                "departments",
                "cohort:2025:department:csc",
                json!({"name":{"ja":"情報工学系","en":"Computer Science"},"syllabusScope":"school",
                    "unitCode":"0-904-342000-0-0","guidePdf":"https://example.org/csc.pdf",
                    "admissionYear":2025,
                    "provenance":{"source":[]}}),
            ),
        ),
        (
            "recommended_courses",
            stored("recommended_courses", "cohort:2025:recommended:csc:CSC.T241:A", recommended),
        ),
        (
            "important_dates",
            stored(
                "important_dates",
                "important-date:2026:registration",
                json!({"startDate":"2026-09-25","endDate":"2026-10-05","label":{"ja":"申告"},
                    "category":"registration","sourceIds":["notice"],"labelEnglishSource":"official",
                    "academicYear":2026,"sourceKey":"reference:important-dates:2026:registration",
                    "provenance":{"source":[notice]}}),
            ),
        ),
        (
            "class_schedules",
            stored(
                "class_schedules",
                "class-schedule:2026:physics-lab",
                json!({"courseCode":"LAS.P106","classLabel":{"ja":"A"},"offeringIds":["202600001"],
                    "quarters":["3Q","4Q"],"sourceIds":["notice"],"academicYear":2026,
                    "sessions":[{"date":"2026-10-06","kind":"orientation"},
                        {"date":"2026-10-13","kind":"lab","group":"red","number":"1"}],
                    "sourceKey":"reference:class-schedules:2026:physics-lab",
                    "provenance":{"source":[notice]}}),
            ),
        ),
        (
            "exams",
            stored(
                "exams",
                "exam:2026:undergraduate:3q:42",
                json!({"kind":"exam","status":"scheduled","quarter":"3Q","courseCode":"PHY.Q206",
                    "date":"2026-11-27","label":{"ja":"量子力学"},"sourceIds":["notice"],
                    "room":{"ja":"W9-101"},"periods":[3,4],"startTime":"10:45","endTime":"12:25",
                    "syllabusCourseId":"202601691","classLabel":{"ja":"A"},"notes":{"ja":"持込可"},
                    "sourcePages":[1],"rooms":[{"ja":"W9-101"}],"academicYear":2026,
                    "level":"undergraduate","courseId":"8892d064.2026.202601691",
                    "sourceKey":"reference:exams:2026:undergraduate:3q:42",
                    "provenance":{"source":[notice],"dataUrl":"https://example.org/3q.json"}}),
            ),
        ),
        (
            "exams",
            stored(
                "exams",
                "exam-week-class:2026:undergraduate:3q:7",
                json!({"kind":"class","status":"scheduled","quarter":"3Q","courseCode":"LAS.A101",
                    "date":"2026-11-28","label":{"ja":"補講"},"sourceIds":[],"room":null,
                    "periods":null,"startTime":null,"endTime":null,"syllabusCourseId":null,
                    "classLabel":null,"notes":null,"sourcePages":[],"rooms":[],"academicYear":2026,
                    "level":"undergraduate"}),
            ),
        ),
    ]
}

/// What 教務's pages give.
fn kyomu_samples() -> Vec<(&'static str, Value)> {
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
    for table in SCHOOL_TABLES.iter().map(|known| known.name) {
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
            .write::<_, DataError>(None, |tx| upsert_row(tx, table, &sample))
            .unwrap();
        let rows = read_rows(&store.test_connection(), table).unwrap();
        assert_eq!(row(&rows, sample["id"].as_str().unwrap()), &sample, "{table}");
    }
    let covered: BTreeSet<_> = samples().into_iter().map(|(table, _)| table).collect();
    let known: BTreeSet<_> = SCHOOL_TABLES.iter().map(|known| known.name).collect();
    assert_eq!(covered, known);
}

/// An older store's JSON rows are all there after their tables get columns, a
/// row the school no longer lists stays missing, and a read that finds what
/// was stored before writes nothing. A row that cannot be read is left out, and
/// only what it came from is read again: a course as if for the first time, so
/// that a material left out does not come back as new.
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
    let course = Key::new(Dataset::LmsCourse, "42");
    store
        .write::<_, DataError>(None, |tx| {
            for (table, sample) in &kept {
                upsert_row(tx, table, sample)?;
            }
            for key in [&gpa, &grades, &course] {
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
                     ('no-json','{','h','','kyomu',1);
             INSERT INTO lms_items(id,value,hash,updated_at,updated_by,rev)
               VALUES('no-session','{\"id\":\"no-session\"}','h','','lms',1);
             DROP TABLE room_changes;
             CREATE TABLE room_changes (offering_id TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO room_changes VALUES
               ('202602433','{\"offeringId\":\"202602433\",
                 \"changedAt\":\"2026-10-02T00:00:00.123456Z\",\"rooms\":[[\"W9-101\",\"W935\"]]}'),
               ('202602434','{}');",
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
    let changes = course_rooms::changes(&connection).unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].rooms, [("W9-101".to_owned(), "W935".to_owned())]);
    assert_eq!(changes[0].changed_at.to_rfc3339(), "2026-10-02T00:00:00.123456+00:00");
    let due = |key: &Key| !key_state(&store, key).unwrap().due_marks.is_empty();
    assert!(due(&gpa) && due(&course) && !due(&grades));
    let read_before = |key: &Key| key_state(&store, key).unwrap().fetched_at.is_some();
    assert!(read_before(&gpa) && !read_before(&course));
    let hashes: i64 = connection
        .query_row("SELECT count(*) FROM grades WHERE hash='stored'", [], |row| row.get(0))
        .unwrap();
    assert_eq!(hashes, 2);
}

/// The LMS gives a section's numbers as numbers or as text, and old rows hold
/// both.
#[test]
fn a_section_is_read_however_the_page_writes_it() {
    let given = json!([{"id":"7","number":" 2","title":"第2回","visible":1,"anchor":null},{}]);
    let sections: Vec<app_rules::workspace::school_records::LmsSection> =
        serde_json::from_value(given).unwrap();
    let read = json!([{"id":7,"number":2,"title":"第2回"},{}]);
    assert_eq!(serde_json::to_value(sections).unwrap(), read);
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

/// The last column-based catalog used an independent FTS row id and
/// stored the guide in two places. Keep the order and rebuild search once.
#[test]
fn old_guide_order_and_search_survive_upgrade_edits_and_compaction() {
    let store = data("guide-and-search-upgrade");
    let directory = store.directory().to_owned();
    let mut offering = reference_samples().remove(0).1;
    store.catalog_upsert_offerings(&[offering.clone()]).unwrap();
    for (table, sample) in reference_samples() {
        if matches!(table, "departments" | "recommended_courses") {
            store
                .write::<_, DataError>(None, |tx| upsert_row(tx, table, &sample))
                .unwrap();
        }
    }
    let db = store.test_connection();
    db.execute_batch(
        r#"DROP INDEX guide_by_year;
           ALTER TABLE recommended_courses DROP COLUMN position;
           ALTER TABLE departments ADD COLUMN recommended TEXT;
           UPDATE departments SET recommended='[{"code":"CSC.T241","group":"B"},{"code":"CSC.T241","group":"A"}]';
           UPDATE offerings_fts SET rowid=78;
           CREATE TABLE previous AS SELECT * FROM offerings;
           ALTER TABLE previous DROP COLUMN row_id;
           DROP TABLE offerings;
           CREATE TABLE IF NOT EXISTS offerings (
             id TEXT PRIMARY KEY NOT NULL, rev INTEGER NOT NULL,
             updated_at TEXT NOT NULL, updated_by TEXT NOT NULL, deleted_at TEXT,
             year INTEGER NOT NULL, quarters TEXT NOT NULL, code TEXT NOT NULL, class TEXT,
             source_key TEXT, unit_code TEXT, units TEXT, title TEXT NOT NULL, instructors TEXT NOT NULL,
             instruction_language TEXT NOT NULL, format TEXT NOT NULL, credits TEXT NOT NULL,
             schedule TEXT NOT NULL, intensive INTEGER NOT NULL, syllabus_url TEXT NOT NULL,
             syllabus_written INTEGER, catalog_file TEXT, last_seen_at TEXT, missing_since TEXT
           ) STRICT;
           INSERT INTO offerings SELECT * FROM previous;
           DROP TABLE previous;"#
    ).unwrap();
    let old = migrations::store_version(
        migrations::USER_SCHEMA_VERSION,
        migrations::SCHOOL_SCHEMA_VERSION - 2,
    );
    db.pragma_update(None, "user_version", old).unwrap();
    drop((db, store));
    let store = DataStore::initialize_dir(directory).unwrap().0;
    let db = store.test_connection();
    assert_eq!(
        db.query_row("SELECT position FROM recommended_courses", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    let indexed = |word: &str| {
        db.query_row(
        "SELECT count(*) FROM offerings_fts f JOIN offerings o ON f.rowid=o.row_id AND f.offering_id=o.id WHERE offerings_fts MATCH ?1",
        [word],|r| r.get::<_,i64>(0)).unwrap()
    };
    assert_eq!(indexed("Computing"), 1);
    offering["title"]["en"] = json!("Robotics");
    assert_eq!(store.catalog_upsert_offerings(&[offering.clone()]).unwrap(), 1);
    assert_eq!(store.catalog_upsert_offerings(&[offering]).unwrap(), 0);
    db.execute_batch("VACUUM").unwrap();
    assert_eq!(indexed("Computing"), 0);
    assert_eq!(indexed("Robotics"), 1);
    assert_eq!(
        db.query_row("SELECT count(*) FROM offerings_fts", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
}
