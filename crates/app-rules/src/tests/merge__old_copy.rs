use super::*;
use crate::merge::document::{records, version, write, Record};

const COURSE: &str = "8892d064.2026.202601691";

fn stamped(rev: u64, at: &str, by: &str, content: Value) -> Value {
    let mut row = json!({"id":"row","rev":rev,"updatedAt":at,"updatedBy":by});
    let content = content.as_object().unwrap().clone();
    row.as_object_mut().unwrap().extend(content);
    row
}

fn copy(table: &str, rows: &[&Value]) -> Value {
    json!({"tables": {table: rows}})
}

/// The one record of `table`, as `copies` converted apart and merged in this
/// order show it.
fn merged(table: &str, copies: &[Value]) -> (String, Value) {
    let (id, record) = record(table, copies);
    let kind = if table == SETTINGS { &id } else { table };
    let row = Value::Object(record.row(kind));
    (id, row)
}

fn record(table: &str, copies: &[Value]) -> (String, Record) {
    let mut doc = new().unwrap();
    for copy in copies {
        doc.merge(&mut convert(copy).unwrap()).unwrap();
    }
    let found = records(&mut doc, Some(table)).unwrap().remove(table);
    let mut found = found.unwrap_or_default().into_iter();
    let one = found.next().unwrap();
    assert_eq!(found.count(), 0);
    one
}

const JAN: [&str; 6] = [
    "2026-01-01T00:00:00Z",
    "2026-01-02T00:00:00Z",
    "2026-01-03T00:00:00Z",
    "2026-01-04T00:00:00Z",
    "2026-01-05T00:00:00Z",
    "2026-01-06T00:00:00Z",
];

fn ms(at: &str) -> i64 {
    milliseconds(at)
}

/// Three devices hold different old copies of one course's edits. One of them
/// upgrades long after the others, when the document has edits made since.
#[test]
fn devices_converting_apart_in_any_order_and_late_come_to_the_same() {
    let rooms = json!([{"slot":"2026-1Q:1:5-8","room":"M-178","base":"M-157"}]);
    let base = json!({"courseId":COURSE,"sourceKey":"s","color":"#111111"});
    let with = |more: Value| {
        let mut row = base.clone();
        row.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        row
    };
    let mut phone = stamped(3, JAN[2], "phone", with(json!({"title":"Mine"})));
    phone["history"] = json!({"rev":3,"fields":{
        "courseId":[ms(JAN[0]),0,"phone"],"sourceKey":[ms(JAN[0]),0,"phone"],
        "color":[ms(JAN[0]),0,"phone"],"title":[ms(JAN[2]),0,"phone"]}});
    // Another id for the same course, and a field cleared.
    let mut laptop = stamped(2, JAN[1], "laptop", with(json!({"rooms":rooms})));
    laptop["id"] = json!("other");
    laptop["history"] = json!({"rev":2,"fields":{
        "color":[ms(JAN[1]),0,"laptop"],"instructor":[ms(JAN[1]),0,"laptop"],
        "rooms/2026-1Q:1:5-8":[ms(JAN[1]),0,"laptop"]}});
    laptop["color"] = json!("#222222");
    let tablet = stamped(1, JAN[0], "tablet", with(json!({"instructor":"Someone"})));
    let copies = [phone, laptop, tablet].map(|row| copy("course_overrides", &[&row]));

    let mut documents = Vec::new();
    for order in [[0, 1, 2], [2, 1, 0], [1, 2, 0]] {
        let mut doc = new().unwrap();
        doc.merge(&mut convert(&copies[order[0]]).unwrap()).unwrap();
        doc.merge(&mut convert(&copies[order[1]]).unwrap()).unwrap();
        // An edit made before the last device upgraded, later than all it has.
        let id = format!("course_overrides:{COURSE}");
        let edit = (field_key("course_overrides", &id, "title"), json!("Newer"));
        let now = JAN[4].parse().unwrap();
        write(&mut doc, [edit], now, "phone", Origin::Edit).unwrap();
        doc.merge(&mut convert(&copies[order[2]]).unwrap()).unwrap();
        let held = version(&mut doc);
        // Converting a copy again adds nothing.
        doc.merge(&mut convert(&copies[order[0]]).unwrap()).unwrap();
        assert_eq!(version(&mut doc), held);
        let found = records(&mut doc, None).unwrap();
        documents.push(found["course_overrides"][&id].row("course_overrides"));
    }
    assert_eq!(documents[0], documents[1]);
    assert_eq!(documents[0], documents[2]);
    let row = &documents[0];
    assert_eq!(row["title"], "Newer");
    assert_eq!(row["color"], "#222222");
    assert_eq!(row["rooms"], rooms);
    assert!(row.get("instructor").is_none(), "cleared later than it was written");
}

/// 1.4.2 rewrote a row from the fields it knew and kept no history: what it
/// left out is not cleared, what it wrote out empty is.
#[test]
fn a_row_of_an_earlier_version_clears_only_what_it_writes_out() {
    let rooms = json!([{"slot":"2026-1Q:1:5-8","room":"M-178","base":"M-157"}]);
    let content = json!({"courseId":COURSE,"sourceKey":"s","title":"Old","color":"#111111",
        "rooms":rooms,"extraClasses":["2026-05-01"]});
    let laptop = stamped(6, JAN[1], "laptop", content);
    let aware = json!({"courseId":COURSE,"sourceKey":"s","color":"#333333","title":null});
    let mut aware = stamped(7, JAN[2], "old phone", aware);
    // The history of the revision before it.
    aware["history"] = json!({"rev":6,"fields":{"color":[ms(JAN[1]),0,"laptop"]}});
    let (id, row) = merged(
        "course_overrides",
        &[
            copy("course_overrides", &[&laptop]),
            copy("course_overrides", &[&aware]),
        ],
    );
    assert_eq!(id, format!("course_overrides:{COURSE}"));
    assert_eq!(row["color"], "#333333");
    assert!(row.get("title").is_none());
    assert_eq!(row["rooms"], rooms);
    assert_eq!(row["extraClasses"], json!(["2026-05-01"]));

    let marks = |rev, at, by, hidden: bool, pinned: bool| {
        let row = json!({"sourceKey":"s","hidden":hidden,"pinned":pinned});
        copy("assignment_marks", &[&stamped(rev, at, by, row)])
    };
    let pinned = marks(1, JAN[0], "phone", false, true);
    let unpinned = marks(2, JAN[1], "phone", true, false);
    let (_, row) = merged("assignment_marks", &[unpinned, pinned]);
    assert_eq!((&row["hidden"], &row["pinned"]), (&json!(true), &json!(false)));
}

#[test]
fn a_deletion_of_an_old_copy_goes_by_its_time_and_not_to_what_superseded_it() {
    let row = |id: &str, rev, at, content: Value| {
        let mut row = stamped(rev, at, "phone", content);
        row["id"] = json!(id);
        row
    };
    let room = |room: &str| json!({"targetKey":"k","targetKind":"exam","hidden":false,"room":room});
    let mut gone = row("b", 3, JAN[2], room("W1"));
    gone["deletedAt"] = json!(JAN[2]);
    let live = row("a", 4, JAN[1], room("W2"));
    let schedule = "schedule_overrides";
    let (_, joined) = merged(schedule, &[copy(schedule, &[&gone, &live])]);
    assert_eq!((&joined["room"], &joined["deletedAt"]), (&json!("W2"), &Value::Null));
    // Deleted on one device, edited later or earlier on another.
    for (at, deleted) in [(JAN[1], json!(JAN[2])), (JAN[3], Value::Null)] {
        let edited = row("a", 1, at, room("W3"));
        let copies = [copy(schedule, &[&gone]), copy(schedule, &[&edited])];
        assert_eq!(merged(schedule, &copies).1["deletedAt"], deleted);
    }

    // The person's copy of a school course that took its formal id left a
    // deleted row under the old one.
    let course = |id: &str, at| {
        row(id, 2, at, json!({"termId":"2026-1Q","offeringId":"202601691","title":"Mine"}))
    };
    let mut left = course("u1", JAN[3]);
    left["deletedAt"] = json!(JAN[3]);
    let moved = course(COURSE, JAN[1]);
    let (id, kept) = merged("manual_courses", &[copy("manual_courses", &[&left, &moved])]);
    assert_eq!(id, COURSE);
    assert_eq!(kept["title"], "Mine");
}

#[test]
fn the_defaults_a_new_device_starts_with_give_way_to_any_edit() {
    let setting = |rev, at, by, key: &str, value: Value| {
        let row = json!({"key":key,"value":value,"rev":rev,"updatedAt":at,"updatedBy":by});
        copy(SETTINGS, &[&row])
    };
    let key = "academicProfile";
    let seed = json!({"name":"Personal program","gradePath":[],"years":[]});
    let mine = json!({"name":"Mine","admissionYear":2025,"gradePath":[],"years":[]});
    let edited = setting(2, JAN[1], "phone", key, mine.clone());
    let fresh = setting(1, JAN[5], "laptop", key, seed);
    assert_eq!(merged(SETTINGS, &[edited, fresh]).1["value"], mine);

    let mut removed = setting(2, JAN[1], "phone", "terms", json!(["2026-4Q"]));
    removed["tables"][SETTINGS][0]["history"] = json!({"rev":2,"fields":{
        "value/2026-3Q":[ms(JAN[1]),0,"phone"],"value/2026-4Q":[ms(JAN[1]),0,"phone"]}});
    let fresh = setting(1, JAN[5], "laptop", "terms", json!(["2026-3Q"]));
    assert_eq!(merged(SETTINGS, &[removed, fresh]).1["value"], json!(["2026-4Q"]));

    // One row of every preference, as old releases had, beside the edit of one.
    let bundle = json!({"theme":"moss","departmentId":"cs"});
    let old = setting(9, JAN[0], "phone", "userPreferences", bundle);
    let theme = setting(1, JAN[1], "laptop", "preference.theme", json!("sky"));
    let mut doc = convert(&old).unwrap();
    doc.merge(&mut convert(&theme).unwrap()).unwrap();
    let found = &records(&mut doc, None).unwrap()[SETTINGS];
    let value = |key: &str| Value::Object(found[key].row(key))["value"].clone();
    assert_eq!(value("preference.theme"), "sky");
    assert_eq!(value("preference.departmentId"), "cs");
    assert!(!found.contains_key("userPreferences"));
}

/// What a person wrote in a session record holds over what a later
/// conversion on another device worked out.
#[test]
fn a_conversion_never_outranks_the_person_in_a_session_record() {
    let at = |ms: &str, by: &str| json!([milliseconds(ms), 0, by]);
    let row = |by: Value, at: &str, target: Value| {
        let mut row = stamped(1, at, "phone", json!({"courseId":COURSE,"target":target}));
        row["history"] = json!({"rev":1,"fields":{"target":by,"courseId":by}});
        copy("session_records", &[&row])
    };
    let mine = row(at(JAN[0], "phone"), JAN[0], json!({"a":1}));
    let inferred = row(at(JAN[4], "laptop~converted"), JAN[4], json!({"a":2}));
    let (_, record) = record("session_records", &[mine, inferred]);
    assert_eq!(record.units()["target"], json!({"a":1}));
    assert!(!record.written().fields["target"].by_conversion());
}
