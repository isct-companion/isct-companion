use super::*;
use chrono::TimeDelta;

const COURSE: &str = "course_overrides:8892d064.2026.202601691";

/// A device, its copy of the document and what its clock says.
struct Device {
    name: &'static str,
    doc: AutoCommit,
    clock: DateTime<Utc>,
}

fn start() -> DateTime<Utc> {
    "2026-04-01T00:00:00Z".parse().unwrap()
}

impl Device {
    fn new(name: &'static str) -> Self {
        Self {
            name,
            doc: new().unwrap(),
            clock: start(),
        }
    }

    fn put(&mut self, field: &str, value: Value) {
        self.clock += TimeDelta::minutes(1);
        let change = (field_key("course_overrides", COURSE, field), value);
        write(&mut self.doc, [change], self.clock, self.name, Origin::Edit).unwrap();
    }

    fn sees(&mut self, other: &mut Self) {
        self.doc.merge(&mut other.doc).unwrap();
    }

    fn record(&mut self) -> Record {
        let mut found = records(&mut self.doc, "course_overrides").unwrap();
        found.remove(COURSE).unwrap()
    }

    /// Every value of the field no edit has replaced, the one that shows first.
    fn values(&mut self, field: &str) -> Vec<Edit> {
        read(
            &mut self.doc,
            DateTime::<Utc>::MAX_UTC,
            &field_key("course_overrides", COURSE, field),
        )
        .unwrap()
    }

    fn shows(&mut self, field: &str) -> Value {
        Value::Object(self.record().row("course_overrides"))[field].clone()
    }
}

/// Merged both ways, which must say the same.
fn synced(a: &mut Device, b: &mut Device) {
    a.sees(b);
    b.sees(a);
    assert_eq!(version(&mut a.doc), version(&mut b.doc));
    assert_eq!(a.record().0, b.record().0);
}

#[test]
fn first_edits_of_one_object_on_two_devices_keep_both_fields() {
    let (mut phone, mut laptop) = (Device::new("phone"), Device::new("laptop"));
    phone.put("color", json!("#111111"));
    laptop.put("title", json!("Mine"));
    synced(&mut phone, &mut laptop);
    assert_eq!(phone.shows("color"), "#111111");
    assert_eq!(phone.shows("title"), "Mine");
    assert_eq!(phone.values("color").len(), 1);
}

/// Automerge itself would show the value with the most edits before it.
#[test]
fn of_edits_that_did_not_see_each_other_the_later_shows_and_the_other_is_kept() {
    let (mut phone, mut laptop) = (Device::new("phone"), Device::new("laptop"));
    for color in ["#111111", "#222222", "#333333"] {
        phone.put("color", json!(color));
    }
    laptop.clock += TimeDelta::hours(1);
    laptop.put("color", json!("#444444"));
    synced(&mut phone, &mut laptop);
    assert_eq!(phone.shows("color"), "#444444");
    let kept = laptop.values("color");
    let kept: Vec<_> = kept.iter().map(|edit| (&edit.value, &*edit.at.2)).collect();
    assert_eq!(kept, [(&json!("#444444"), "laptop"), (&json!("#333333"), "phone")]);
    // One that comes to a field already in conflict changes what shows too.
    let before = phone.doc.get_heads();
    let mut tablet = Device::new("tablet");
    tablet.clock += TimeDelta::hours(2);
    tablet.put("color", json!("#555555"));
    phone.sees(&mut tablet);
    assert_eq!(phone.shows("color"), "#555555");
    let edited = tables_since(&mut phone.doc, &before);
    assert_eq!(edited, ["course_overrides".to_owned()].into());
    // Choosing the other is an edit that saw both.
    laptop.sees(&mut phone);
    laptop.put("color", json!("#333333"));
    synced(&mut phone, &mut laptop);
    assert_eq!(phone.shows("color"), "#333333");
    assert_eq!(phone.values("color").len(), 1);
}

/// A choice can decide a field and leave it as it was.
#[test]
fn writing_the_value_a_field_already_has_is_an_edit() {
    let (mut phone, mut laptop) = (Device::new("phone"), Device::new("laptop"));
    phone.put("color", json!("#111111"));
    laptop.sees(&mut phone);
    phone.put("color", json!("#222222"));
    laptop.clock += TimeDelta::hours(1);
    laptop.put("color", json!("#111111"));
    synced(&mut phone, &mut laptop);
    assert_eq!(phone.shows("color"), "#111111");
}

#[test]
fn an_edit_that_saw_the_other_wins_on_a_clock_two_hours_slow() {
    let (mut phone, mut laptop) = (Device::new("phone"), Device::new("laptop"));
    laptop.clock -= TimeDelta::hours(2);
    phone.put("color", json!("#111111"));
    laptop.sees(&mut phone);
    laptop.put("color", json!("#222222"));
    synced(&mut phone, &mut laptop);
    assert_eq!(phone.shows("color"), "#222222");
}

#[test]
fn a_deletion_holds_until_a_later_edit() {
    let (mut phone, mut laptop) = (Device::new("phone"), Device::new("laptop"));
    phone.put("color", json!("#111111"));
    laptop.sees(&mut phone);
    // An edit made before the deletion, which did not know of it.
    laptop.put("title", json!("Mine"));
    phone.clock += TimeDelta::hours(1);
    phone.put(DELETED, json!("2026-04-01T01:00:00Z"));
    synced(&mut phone, &mut laptop);
    assert_eq!(laptop.shows(DELETED), "2026-04-01T01:00:00Z");
    // One made after it brings the record back, everything in it included.
    let mut tablet = Device::new("tablet");
    tablet.clock += TimeDelta::hours(2);
    tablet.put("instructor", json!("Someone"));
    synced(&mut phone, &mut tablet);
    assert_eq!(phone.shows(DELETED), Value::Null);
    assert_eq!(phone.shows("title"), "Mine");
}

#[test]
fn a_cleared_field_stays_cleared_and_a_list_merges_item_by_item() {
    let (mut phone, mut laptop) = (Device::new("phone"), Device::new("laptop"));
    let mark = |day: &str, section: u64| json!({"occurrence": day, "sectionId": section});
    phone.put("lessonLog/d1", mark("d1", 1));
    phone.put("title", json!("Mine"));
    laptop.sees(&mut phone);
    laptop.clock = phone.clock;
    laptop.put("lessonLog/d1", Value::Null);
    laptop.put("title", Value::Null);
    phone.put("lessonLog/d3", mark("d3", 3));
    laptop.put("lessonLog/d2", mark("d2", 2));
    synced(&mut phone, &mut laptop);
    assert_eq!(phone.shows("title"), Value::Null);
    // In the order they were written.
    assert_eq!(phone.shows("lessonLog"), json!([mark("d3", 3), mark("d2", 2)]));
}

#[test]
fn incremental_chunks_arrive_in_any_order_and_more_than_once() {
    let mut phone = Device::new("phone");
    let mut chunks = vec![phone.doc.save()];
    for color in ["#111111", "#222222", "#333333"] {
        phone.put("color", json!(color));
        chunks.push(phone.doc.save_incremental());
    }
    let mut laptop = Device::new("laptop");
    for chunk in [3, 1, 1, 2, 0, 3] {
        laptop.doc.load_incremental(&chunks[chunk]).unwrap();
    }
    assert_eq!(version(&mut laptop.doc), version(&mut phone.doc));
    assert_eq!(laptop.shows("color"), "#333333");
}

#[test]
fn a_document_of_a_later_format_is_refused() {
    let mut later = new().unwrap();
    later
        .put(ROOT, FORMAT_KEY, (FORMAT + 1).to_string())
        .unwrap();
    // Another device still writes this version's.
    let mut mine = Device::new("phone");
    mine.doc.merge(&mut later).unwrap();
    assert_eq!(format(&mine.doc).unwrap(), FORMAT + 1);
    assert!(load(&mine.doc.save()).is_err());
    assert!(load(&AutoCommit::new().save()).is_err());
    assert!(load(b"{}").is_err());
}

#[test]
fn a_recovery_point_is_the_state_then() {
    let mut phone = Device::new("phone");
    phone.put("color", json!("#111111"));
    phone.put("title", json!("Mine"));
    phone.clock += TimeDelta::hours(1);
    phone.put("title", Value::Null);
    phone.put("color", json!("#222222"));
    let now = phone.clock + TimeDelta::minutes(1);
    let points = recovery_points(&mut phone.doc, now).unwrap();
    assert_eq!(points.len(), 1, "{points:?}");
    assert_eq!(points[0].device, "phone", "its id, until it is named");
    let mut then = Device {
        doc: state_at(&mut phone.doc, &points[0].heads).unwrap(),
        ..Device::new("phone")
    };
    assert_eq!(then.shows("color"), "#111111");
    assert_eq!(then.shows("title"), "Mine");

    // A restore within the same run of edits leaves the way back to them.
    let back = [(field_key("course_overrides", COURSE, "color"), json!("#111111"))];
    write(&mut phone.doc, back, phone.clock, "phone", Origin::Restore).unwrap();
    name_device(&mut phone.doc, "phone", "Pixel").unwrap();
    let named = version(&mut phone.doc);
    name_device(&mut phone.doc, "phone", "Pixel").unwrap();
    assert_eq!(version(&mut phone.doc), named);
    let points = recovery_points(&mut phone.doc, now).unwrap();
    assert_eq!(points.len(), 2, "{points:?}");
    assert_eq!(points[0].device, "Pixel");
    then.doc = state_at(&mut phone.doc, &points[0].heads).unwrap();
    assert_eq!(then.shows("color"), "#222222");
}

/// An id may hold what separates a key's parts.
#[test]
fn a_key_reads_back_as_the_record_it_names() {
    for id in ["a/b", "a%2Fb", "%"] {
        let key = field_key("personal_events", id, "value/x");
        assert_eq!(parse_key(&key), Some(("personal_events", id.to_owned(), "value/x")));
    }
}

#[test]
fn a_future_concurrent_edit_never_advances_a_local_clock_or_overrides_a_choice() {
    let (mut a, mut b) = (Device::new("a"), Device::new("b"));
    a.put("color", json!("one"));
    b.sees(&mut a);
    a.put("color", json!("two"));
    b.clock += TimeDelta::days(200);
    b.put("color", json!("future"));
    a.sees(&mut b);
    let key = field_key("course_overrides", COURSE, "color");
    let candidates = read(&mut a.doc, a.clock, &key).unwrap();
    assert_eq!(candidates.len(), 2);
    assert_eq!(candidates[0].value, "two");
    assert!(candidates[1].ahead);
    assert_eq!(read(&mut a.doc, b.clock, &key).unwrap()[0].value, "future");
    a.put("color", json!("two"));
    let chosen = read(&mut a.doc, b.clock, &key).unwrap();
    assert_eq!(chosen.len(), 1);
    assert_eq!(chosen[0].value, "two");
    assert_eq!(chosen[0].at.0, a.clock.timestamp_millis());
    assert!(!ahead(a.clock.timestamp_millis() + 300_000, a.clock));
    assert!(ahead(a.clock.timestamp_millis() + 300_001, a.clock));
}

#[test]
fn an_observed_delete_or_edit_follows_causality_across_a_clock_rollback() {
    let mut phone = Device::new("phone");
    phone.clock += TimeDelta::days(30);
    phone.put("title", json!("before"));
    phone.clock = start();
    phone.put(DELETED, json!(time(phone.clock.timestamp_millis())));
    assert!(phone.record().deleted_at().is_some());
    phone.clock -= TimeDelta::days(1);
    phone.put("color", json!("#333333"));
    assert!(phone.record().deleted_at().is_none());
    let points = recovery_points(&mut phone.doc, phone.clock).unwrap();
    assert_eq!(points.len(), 2);
    let mut past = state_at(&mut phone.doc, &points[0].heads).unwrap();
    let deleted = records(&mut past, "course_overrides").unwrap();
    assert!(deleted[COURSE].deleted_at().is_some());
    assert_eq!(deleted[COURSE].0["title"].value, "before");
    assert!(!deleted[COURSE].0.contains_key("color"));
}
