use super::*;
use serde_json::json;

/// What a later version added to the record, to an object in it or to an item
/// of a list stays; what this version knows and left out is cleared.
#[test]
fn a_local_write_keeps_the_fields_a_later_version_added() {
    let write = |kind: &str, mut previous: Value, next: Value| {
        let stamps =
            json!({"id":"o","rev":1,"updatedAt":"2026-01-01T00:00:00Z","updatedBy":"laptop"});
        let row = previous.as_object_mut().unwrap();
        row.extend(stamps.as_object().unwrap().clone());
        let mut next = split(kind, &next);
        keep_unread(kind, &previous, &mut next);
        json!(next)
    };
    let base = |date: &str| json!({"date":date,"room":"W1","term":"2026-1Q","code":"C","kind":"exam","title":"T"});
    let mut previous = json!({"targetKey":"k","hidden":false,"later":1,"room":"W1",
        "base":base("2026-04-23"),"exam":{"room":"W2","date":"2026-04-24","later":{"deep":1}}});
    previous["base"]["later"] = json!(1);
    let next = json!({"targetKey":"k","base":base("2026-04-27"),"exam":{"room":"W3"}});
    let written = write("schedule_overrides", previous, next);
    assert_eq!(written["later"], 1);
    assert_eq!(written["base"]["later"], 1);
    assert_eq!(written["base"]["date"], "2026-04-27");
    assert!(written.get("room").is_none());
    let exam = json!({"room":"W3","later":{"deep":1}});
    assert_eq!(written["exam"], exam, "a cleared date stays cleared");

    let days =
        |first: &str| json!([{"date":first,"periods":[1,2]},{"date":"2026-08-05","periods":null}]);
    let schedule = |days: Value| {
        json!({"courseId":"c","from":"2026-08-03","to":"2026-08-05",
        "periods":[1,8],"days":days})
    };
    let mut held = days("2026-08-03");
    held[0]["later"] = json!(1);
    held[1]["later"] = json!(2);
    let next = schedule(days("2026-08-04"));
    let written = write("intensive_schedules", schedule(held.clone()), next);
    assert!(
        written["when"]["days"][0].get("later").is_none(),
        "a changed day is written anew"
    );
    assert_eq!(written["when"]["days"][1], held[1]);

    let content = json!({"courseId":"course","sourceKey":"s","lessonLog":[
        {"occurrence":"d1","sectionId":1,"later":1},{"occurrence":"d2","sectionId":2,"later":2}]});
    let next = json!({"courseId":"course","sourceKey":"s","lessonLog":[
        {"occurrence":"d2","sectionId":3},{"occurrence":"d3","sectionId":4}]});
    let written = write("course_overrides", content, next);
    assert!(written.get("lessonLog/d1").is_none());
    let kept = json!({"occurrence":"d2","sectionId":3,"later":2});
    assert_eq!(written["lessonLog/d2"], kept);
    assert_eq!(written["lessonLog/d3"], json!({"occurrence":"d3","sectionId":4}));
}

/// Fields that mean something together are written together, a switch that is
/// off says nothing on a new record, and a decided field is written unchanged.
#[test]
fn an_edit_writes_only_what_it_changes() {
    let at = |start: &str, end: &str, room: Option<&str>| {
        let row = json!({"id":"o","targetKey":"k","hidden":false,"startTime":start,"endTime":end,"room":room});
        split("schedule_overrides", &row)
    };
    let (old, new) = (at("09:00", "10:00", Some("W1")), at("09:00", "09:30", None));
    let when = json!({"startTime":"09:00","endTime":"09:30"});
    let changed = changes(&old, new.clone(), &[].into());
    assert_eq!(json!(changed), json!({"when":when,"room":null}));
    let first = changes(&Units::new(), new.clone(), &[].into());
    assert_eq!(json!(first), json!({"when":when,"targetKey":"k"}));
    let decided = ["when".to_owned(), "mark".to_owned()].into();
    let decided = changes(&new, new.clone(), &decided);
    assert_eq!(json!(decided), json!({"when":when,"mark":null}));
}
