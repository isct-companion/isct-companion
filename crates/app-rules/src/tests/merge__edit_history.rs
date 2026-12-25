use super::*;
use crate::merge::local_edit;
use crate::merge::order::compare;
use crate::workspace::{
    checks::validate_user_record, settings::validate_setting, versions::setting_version,
};

const T: &str = "course_overrides";

fn stamped(rev: u64, at: &str, by: &str, content: Value) -> Value {
    let mut row = json!({"rev":rev,"updatedAt":format!("2026-01-{at}T00:00:00Z"),"updatedBy":by});
    row.as_object_mut()
        .unwrap()
        .extend(content.as_object().unwrap().clone());
    if row["deletedAt"].is_string() {
        row["deletedAt"] = row["updatedAt"].clone();
    }
    row
}

/// `previous` edited on `by`, as a local write stores it.
fn edit(kind: &str, previous: Option<&Value>, at: &str, by: &str, content: Value) -> Value {
    let mut next = stamped(previous.map_or(0, revision) + 1, at, by, content);
    record(
        kind,
        previous,
        &mut next,
        &Restored::default(),
        &BTreeSet::new(),
    );
    next
}

/// Merged both ways round and again with each side: always one record.
fn merged(kind: &str, a: &Value, b: &Value) -> Value {
    let one = merge(kind, a, b);
    assert_eq!(one, merge(kind, b, a));
    assert_eq!(one, merge(kind, &one, a));
    assert_eq!(one, merge(kind, b, &one));
    one
}

/// A writer builds its copy from the fields it knows. What a later version
/// added to the record, to an object in it or to an item a key names stays;
/// what this version knows and left out is cleared.
#[test]
fn a_local_write_keeps_the_fields_a_later_version_added() {
    let write = |kind: &str, previous: &Value, mut next: Value| {
        let at = "2026-01-02T00:00:00Z";
        local_edit::edit(kind, Some(previous), &mut next, 2, at, "phone").unwrap();
        next
    };
    let base = |date: &str| json!({"date":date,"room":"W1","term":"2026-1Q","code":"C","kind":"exam","title":"T"});
    let mut content = json!({"id":"o","targetKey":"k","hidden":false,"later":1,
        "base":base("2026-04-23"),"exam":{"room":"W2","date":"2026-04-24","later":{"deep":1}}});
    content["base"]["later"] = json!(1);
    let previous = stamped(1, "01", "laptop", content);
    let next = json!({"id":"o","targetKey":"k","hidden":false,
        "base":base("2026-04-27"),"exam":{"room":"W3"}});
    let written = write("schedule_overrides", &previous, next);
    assert_eq!(written["later"], 1);
    assert_eq!(written["base"]["later"], 1);
    assert_eq!(written["base"]["date"], "2026-04-27");
    assert_eq!(
        written["exam"],
        json!({"room":"W3","later":{"deep":1}}),
        "a cleared date stays cleared"
    );

    let content = json!({"id":"c","courseId":"course","sourceKey":"s","lessonLog":[
        {"occurrence":"d1","sectionId":1,"later":1},{"occurrence":"d2","sectionId":2,"later":2}]});
    let next = json!({"id":"c","courseId":"course","sourceKey":"s","lessonLog":[
        {"occurrence":"d2","sectionId":3},{"occurrence":"d3","sectionId":4}]});
    assert_eq!(
        write(T, &stamped(1, "01", "laptop", content), next)["lessonLog"],
        json!([{"occurrence":"d2","sectionId":3,"later":2},{"occurrence":"d3","sectionId":4}])
    );
}

#[test]
fn changes_of_different_fields_and_items_are_both_kept() {
    let mark = |day: &str, section: u64| json!({"occurrence": day, "sectionId": section});
    let start = edit(
        T,
        None,
        "01",
        "phone",
        json!({"color":"#111111","lessonLog":[mark("d1", 1), mark("d2", 2)],"extraClasses":["2026-05-01"]}),
    );
    let phone = edit(
        T,
        Some(&start),
        "02",
        "phone",
        json!({"color":"#222222","lessonLog":[mark("d1", 1), mark("d2", 2), mark("d3", 3)],"extraClasses":["2026-05-01"]}),
    );
    let laptop = edit(
        T,
        Some(&start),
        "03",
        "laptop",
        json!({"color":"#111111","title":"Mine","lessonLog":[mark("d2", 2), mark("d4", 4)]}),
    );
    let both = merged(T, &phone, &laptop);
    assert_eq!(both["color"], "#222222");
    assert_eq!(both["title"], "Mine");
    assert_eq!(
        both["lessonLog"],
        json!([mark("d2", 2), mark("d3", 3), mark("d4", 4)])
    );
    assert!(both.get("extraClasses").is_none());
    // It outranks either copy where an earlier version compares whole ones.
    assert!(compare(&both, &phone).is_gt() && compare(&both, &laptop).is_gt());

    // Fields that mean something together change together, and two devices
    // that each turned one switch on a new record on keep both.
    let kind = "schedule_overrides";
    let at = |start: &str, end: &str| json!({"targetKey":"k","startTime":start,"endTime":end,"hidden":false});
    let start = edit(kind, None, "01", "phone", at("09:00", "10:00"));
    let a = edit(kind, Some(&start), "02", "phone", at("12:00", "13:00"));
    let b = edit(kind, Some(&start), "03", "laptop", at("09:00", "09:30"));
    let joined = merged(kind, &a, &b);
    assert_eq!(
        (&joined["startTime"], &joined["endTime"]),
        (&json!("09:00"), &json!("09:30"))
    );
    assert_eq!(joined["hidden"], false);
    let marks = "assignment_marks";
    let switches =
        |hidden: bool, pinned: bool| json!({"sourceKey":"s","hidden":hidden,"pinned":pinned});
    let pin = edit(marks, None, "01", "phone", switches(false, true));
    let hide = edit(marks, None, "02", "laptop", switches(true, false));
    let joined = merged(marks, &pin, &hide);
    assert_eq!(
        (&joined["hidden"], &joined["pinned"]),
        (&json!(true), &json!(true))
    );
}

#[test]
fn an_edit_that_knew_the_other_wins_whatever_the_clocks_say() {
    let start = edit(T, None, "05", "phone", json!({"color":"#111111"}));
    let later = edit(T, Some(&start), "01", "laptop", json!({"color":"#222222"}));
    assert_eq!(merged(T, &start, &later), later);
    // A field cleared, or a list item removed, does not come back.
    let cleared = edit(T, Some(&later), "01", "laptop", json!({"title":"x"}));
    assert_eq!(merged(T, &start, &cleared), cleared);
    // Of two that did not know each other, the later clock's is kept.
    let a = edit(T, Some(&start), "07", "phone", json!({"color":"#333333"}));
    let b = edit(T, Some(&start), "08", "laptop", json!({"color":"#444444"}));
    assert_eq!(merged(T, &a, &b)["color"], "#444444");
}

#[test]
fn a_deletion_holds_until_a_later_edit() {
    let start = edit(T, None, "01", "phone", json!({"color":"#111111"}));
    let gone = json!({"color":"#111111","deletedAt":""});
    let deleted = edit(T, Some(&start), "03", "phone", gone.clone());
    assert_eq!(merged(T, &start, &deleted), deleted);
    let before = edit(T, Some(&start), "02", "laptop", json!({"color":"#222222"}));
    let after = edit(T, Some(&start), "04", "laptop", json!({"color":"#222222"}));
    assert!(merged(T, &deleted, &before)["deletedAt"].is_string());
    let kept = merged(T, &deleted, &after);
    assert!(kept["deletedAt"].is_null());
    assert_eq!(kept["color"], "#222222");
    // Bringing it back is an edit that knew of the deletion, and deleting it
    // again one that knew of that.
    let back = edit(
        T,
        Some(&deleted),
        "02",
        "laptop",
        json!({"color":"#111111"}),
    );
    assert_eq!(merged(T, &deleted, &back), back);
    let again = edit(T, Some(&back), "01", "phone", gone);
    assert_eq!(merged(T, &back, &again), again);
}

#[test]
fn records_of_earlier_versions_merge_by_their_edit_time_and_leave_out_no_one_elses() {
    let room = json!({"slot":"2026-1Q:1:5-8","room":"M-178","base":"M-157"});
    let old = stamped(5, "01", "phone", json!({"color":"#111111","title":"Old"}));
    let laptop = edit(
        T,
        Some(&old),
        "02",
        "laptop",
        json!({"color":"#222222","title":"Old","rooms":[room],"extraClasses":["2026-05-01"]}),
    );
    assert_eq!(merged(T, &old, &laptop), laptop);
    // An earlier version rewrites the row from the fields it knows, leaving
    // the history behind or dropping it (1.4.2 drops rooms and extra classes).
    let mut aware = laptop.clone();
    aware["rev"] = json!(7);
    aware["updatedBy"] = json!("old phone");
    aware["updatedAt"] = json!("2026-01-03T00:00:00Z");
    aware["color"] = json!("#333333");
    for field in ["title", "rooms", "extraClasses"] {
        aware.as_object_mut().unwrap().remove(field);
    }
    let blind = stamped(7, "03", "old phone", json!({"color":"#333333"}));
    for edited in [aware, blind] {
        let joined = merged(T, &laptop, &edited);
        assert_eq!(joined["color"], "#333333");
        assert_eq!(joined["title"], "Old");
        assert_eq!(joined["rooms"], json!([room]));
        assert_eq!(joined["extraClasses"], json!(["2026-05-01"]));
    }
}

#[test]
fn the_defaults_a_new_device_starts_with_give_way_to_any_edit() {
    let setting = |value: Value| json!({"key":"academicProfile","value":value});
    let kind = "academicProfile";
    let seed = |more: Value| {
        let mut value = json!({"name":"Personal program","gradePath":[],"years":[]});
        value
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        setting(value)
    };
    let first = stamped(1, "01", "phone", seed(json!({})));
    let mine = seed(json!({"name":"Mine","admissionYear":2025}));
    let edited = edit(kind, Some(&first), "02", "phone", mine);
    let fresh = stamped(1, "09", "laptop", seed(json!({})));
    assert_eq!(merged(kind, &edited, &fresh)["value"], edited["value"]);
    // Its own first choice joins the rest of the profile.
    let chosen = seed(json!({"teachingPeriods":[1]}));
    let chosen = edit(kind, Some(&fresh), "10", "laptop", chosen);
    let joined = merged(kind, &edited, &chosen);
    assert_eq!(joined["value"]["name"], "Mine");
    assert_eq!(joined["value"]["admissionYear"], 2025);
    assert_eq!(joined["value"]["teachingPeriods"], json!([1]));
    // An earlier version writing a key out null clears it.
    let mut cleared = joined.clone();
    cleared["value"]["teachingPeriods"] = Value::Null;
    cleared.as_object_mut().unwrap().remove(HISTORY);
    cleared["rev"] = json!(revision(&joined) + 1);
    cleared["updatedAt"] = json!("2026-01-11T00:00:00Z");
    assert!(merged(kind, &joined, &cleared)["value"]["teachingPeriods"].is_null());

    // A default quarter removed here is not brought back by a device that
    // never touched its own.
    let terms = |list: Value| json!({"key":"terms","value":list});
    let seeded = |by: &str| stamped(1, "01", by, terms(json!(["2026-3Q"])));
    let removed = edit(
        "terms",
        Some(&seeded("phone")),
        "02",
        "phone",
        terms(json!(["2026-4Q"])),
    );
    let joined = merged("terms", &removed, &seeded("laptop"));
    assert_eq!(joined["value"], json!(["2026-4Q"]));
}

/// Devices that edit, clear, delete, restore and merge in any order, one of
/// them on an earlier version: every grouping of the same copies gives the
/// same record, a valid one, and all end with it.
#[test]
fn any_order_of_merges_gives_the_same_valid_record() {
    let mut random = 7u64;
    let mut next = move |below: usize| {
        random = random
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (random >> 33) as usize % below
    };
    // What the merge decides; the revision only orders copies for an earlier
    // version, and counts the merges made.
    let decided = |kind: &str, row: &Value| {
        let history = History {
            rev: 0,
            ..history_of(kind, row)
        };
        (split(kind, row), json!(history), row["deletedAt"].clone())
    };
    let base = |kind: &str| match kind {
        T => json!({"id":"a","sourceKey":"s","courseId":"c","source":{"provider":"manual"}}),
        "assignment_marks" => {
            json!({"id":"a","sourceKey":"s","hidden":false,"source":{"provider":"manual"}})
        }
        "terms" => json!({"key":kind,"value":["2026-3Q"]}),
        "preference.siteStyle.lms.css" => json!({"key":kind,"value":{"text":"","base":""}}),
        _ => json!({"key":kind,"value":null}),
    };
    for round in 0..1000 {
        let kind = [
            T,
            "assignment_marks",
            "terms",
            "preference.departmentId",
            "preference.siteStyle.lms.css",
        ][round % 5];
        let setting = base(kind).get("key").is_some();
        let seeded = kind == "terms";
        let mut copies: Vec<Value> = (0..4)
            .map(|i| stamped(1, "01", &format!("device {i}"), base(kind)))
            .collect();
        if !seeded {
            copies = vec![copies[0].clone(); 4];
        }
        let mut seen = copies.clone();
        for step in 0..14 {
            let i = next(4);
            let mine = copies[i].clone();
            if next(3) == 0 {
                copies[i] = merge(kind, &mine, &copies[next(4)]);
                seen.push(copies[i].clone());
                continue;
            }
            let mut content = mine.clone();
            for stamp in ["rev", "updatedAt", "updatedBy", "deletedAt"] {
                content.as_object_mut().unwrap().remove(stamp);
            }
            // Restoring an earlier copy brings its own history along.
            if next(6) == 0 {
                content = seen[next(seen.len())].clone();
            }
            content.as_object_mut().unwrap().remove("deletedAt");
            match (kind, next(6)) {
                (_, 0) if !setting => content["deletedAt"] = json!(""),
                (T, 1) => content["title"] = json!(format!("{step}")),
                (T, 2) => drop(content.as_object_mut().unwrap().remove("title")),
                (T, 3) => content["extraClasses"] = json!([format!("2026-05-0{}", 1 + next(3))]),
                (T, _) => content["color"] = json!(["#111111", "#222222"][next(2)]),
                ("assignment_marks", n) => {
                    content[["hidden", "pinned"][n % 2]] = json!(next(2) == 0)
                }
                ("terms", _) => {
                    content["value"] = json!([["2026-3Q"], ["2026-4Q"]][next(2)]);
                }
                ("preference.departmentId", _) => {
                    content["value"] = [json!("cs"), json!("math"), Value::Null][next(3)].clone();
                }
                _ => content["value"] = json!({"text":format!("{step}"),"base":"app"}),
            }
            let day = format!("{:02}", 1 + next(28));
            let device = format!("device {i}");
            copies[i] = if i == 3 {
                // The earlier version: no history, a revision more.
                content.as_object_mut().unwrap().remove(HISTORY);
                stamped(revision(&mine) + 1, &day, &device, content)
            } else {
                edit(kind, Some(&mine), &day, &device, content)
            };
            seen.push(copies[i].clone());
        }
        let [a, b, c, d] = &copies[..] else {
            unreachable!()
        };
        let all = decided(kind, &merge(kind, &merge(kind, &merge(kind, a, b), c), d));
        for other in [
            merge(kind, a, &merge(kind, b, &merge(kind, c, d))),
            merge(kind, &merge(kind, a, b), &merge(kind, c, d)),
            merge(kind, &merge(kind, &merge(kind, d, b), a), c),
        ] {
            assert_eq!(decided(kind, &other), all, "{kind}: {copies:#?}");
        }
        // Through one cloud, every device ends with the same bytes.
        let mut cloud = copies[0].clone();
        for _ in 0..2 {
            for copy in &mut copies {
                cloud = merge(kind, &cloud, copy);
                *copy = cloud.clone();
            }
        }
        let last = copies[3].clone();
        assert_eq!(decided(kind, &last), all);
        assert!(copies.iter().all(|copy| *copy == last), "{copies:#?}");
        if setting {
            validate_setting(kind, &setting_version(&last).unwrap().value).unwrap();
        } else {
            validate_user_record(kind, &last).unwrap();
        }
    }
}
