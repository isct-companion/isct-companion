use super::*;
use serde_json::json;

/// A writer builds its copy from the fields it knows. What a later version
/// added to the record, to an object in it or to an item a key names stays;
/// what this version knows and left out is cleared.
#[test]
fn a_local_write_keeps_the_fields_a_later_version_added() {
    let write =
        |kind: &str, previous: &Value, next: Value| over(kind, Some(previous), next, &[].into());
    let stamps = json!({"rev":1,"updatedAt":"2026-01-01T00:00:00Z","updatedBy":"laptop"});
    let stamped = |mut content: Value| {
        let stamps = stamps.as_object().unwrap().clone();
        content.as_object_mut().unwrap().extend(stamps);
        content
    };
    let base = |date: &str| json!({"date":date,"room":"W1","term":"2026-1Q","code":"C","kind":"exam","title":"T"});
    let mut content = json!({"id":"o","targetKey":"k","hidden":false,"later":1,
        "base":base("2026-04-23"),"exam":{"room":"W2","date":"2026-04-24","later":{"deep":1}}});
    content["base"]["later"] = json!(1);
    let previous = stamped(content);
    let next = json!({"id":"o","targetKey":"k","hidden":false,
        "base":base("2026-04-27"),"exam":{"room":"W3"}});
    let written = write("schedule_overrides", &previous, next.clone());
    assert_eq!(written["later"], 1);
    assert_eq!(written["base"]["later"], 1);
    assert_eq!(written["base"]["date"], "2026-04-27");
    assert_eq!(
        written["exam"],
        json!({"room":"W3","later":{"deep":1}}),
        "a cleared date stays cleared"
    );
    // A restored copy that says the field was cleared is not given it back.
    let named = BTreeSet::from(["later".to_owned()]);
    let restored = over("schedule_overrides", Some(&previous), next, &named);
    assert!(restored.get("later").is_none());

    let content = json!({"id":"c","courseId":"course","sourceKey":"s","lessonLog":[
        {"occurrence":"d1","sectionId":1,"later":1},{"occurrence":"d2","sectionId":2,"later":2}]});
    let next = json!({"id":"c","courseId":"course","sourceKey":"s","lessonLog":[
        {"occurrence":"d2","sectionId":3},{"occurrence":"d3","sectionId":4}]});
    assert_eq!(
        write("course_overrides", &stamped(content), next)["lessonLog"],
        json!([{"occurrence":"d2","sectionId":3,"later":2},{"occurrence":"d3","sectionId":4}])
    );
}

/// Fields that mean something together are written together, a switch that is
/// off says nothing on a new record, and a decided field is written unchanged.
#[test]
fn an_edit_writes_only_what_it_changes() {
    let kind = "schedule_overrides";
    let at = |start: &str, end: &str, room: Option<&str>| json!({"id":"o","targetKey":"k","hidden":false,"startTime":start,"endTime":end,"room":room});
    let (old, new) = (at("09:00", "10:00", Some("W1")), at("09:00", "09:30", None));
    let when = json!({"startTime":"09:00","endTime":"09:30"});
    let changed = changes(kind, Some(&old), &new, &[].into());
    assert_eq!(json!(changed), json!({"when":when,"room":null}));
    let first = changes(kind, None, &new, &[].into());
    assert_eq!(json!(first), json!({"when":when,"targetKey":"k"}));
    let decided = ["when".to_owned(), "mark".to_owned()].into();
    let decided = changes(kind, Some(&new), &new, &decided);
    assert_eq!(json!(decided), json!({"when":when,"mark":null}));
}
