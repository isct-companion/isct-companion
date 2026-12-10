use super::*;
use crate::data::cloud_merge::compare;

const T: &str = "course_overrides";

fn row(rev: u64, at: &str, by: &str, content: Value) -> Value {
    let mut row =
        json!({"id":"a","rev":rev,"updatedAt":format!("2026-01-{at}T00:00:00Z"),"updatedBy":by});
    row.as_object_mut()
        .unwrap()
        .extend(content.as_object().unwrap().clone());
    row
}

/// `previous` edited on `by`, as a local write stores it.
fn edit(kind: &str, previous: Option<&Value>, at: &str, by: &str, content: Value) -> Value {
    let rev = previous.map_or(0, revision) + 1;
    let mut next = row(rev, at, by, content);
    if next["deletedAt"].is_string() {
        next["deletedAt"] = next["updatedAt"].clone();
    }
    record(kind, previous, &mut next);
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
    assert!(conflicts(T, &both).is_empty());
    // It outranks either copy where an earlier version compares whole ones.
    assert!(compare(&both, &phone).is_gt() && compare(&both, &laptop).is_gt());
}

#[test]
fn an_edit_that_saw_the_other_wins_whatever_the_clocks_say() {
    let start = edit(T, None, "05", "phone", json!({"color":"#111111"}));
    let later = edit(T, Some(&start), "01", "laptop", json!({"color":"#222222"}));
    assert_eq!(merged(T, &start, &later), later);
    // A field cleared knowingly does not come back from an old copy.
    let cleared = edit(T, Some(&later), "01", "laptop", json!({"title":"x"}));
    assert_eq!(merged(T, &start, &cleared), cleared);
}

#[test]
fn a_field_both_changed_shows_the_newer_and_is_settled_once_for_every_device() {
    let start = edit(T, None, "01", "phone", json!({"color":"#111111"}));
    let phone = edit(T, Some(&start), "02", "phone", json!({"color":"#222222"}));
    let laptop = edit(T, Some(&start), "03", "laptop", json!({"color":"#333333"}));
    let same = edit(T, Some(&start), "04", "tablet", json!({"color":"#222222"}));
    assert!(conflicts(T, &merged(T, &phone, &same)).is_empty());

    let both = merged(T, &phone, &laptop);
    assert_eq!(both["color"], "#333333");
    let open = conflicts(T, &both);
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].unit, "color");
    assert_eq!(open[0].choices[1].value, Some(json!("#222222")));

    for choice in &open[0].choices {
        let mut next = settled(T, &both, "color", &choice.edit).unwrap().unwrap();
        next["rev"] = json!(revision(&both) + 1);
        next["updatedAt"] = json!("2026-01-05T00:00:00Z");
        next["updatedBy"] = json!("phone");
        record_settled(T, &both, &mut next, "color");
        assert_eq!(next["color"], choice.value.clone().unwrap());
        assert!(conflicts(T, &next).is_empty());
        for old in [&both, &phone, &laptop] {
            assert_eq!(merged(T, &next, old), next);
        }
    }
    // Editing the field settles it as well; editing another does not.
    let recoloured = edit(T, Some(&both), "05", "phone", json!({"color":"#444444"}));
    assert_eq!(merged(T, &recoloured, &laptop), recoloured);
    assert!(conflicts(T, &recoloured).is_empty());
    let titled = edit(
        T,
        Some(&both),
        "05",
        "phone",
        json!({"color":"#333333","title":"x"}),
    );
    assert_eq!(conflicts(T, &titled), open);
}

#[test]
fn a_deletion_holds_against_what_it_knew_and_is_asked_about_the_rest() {
    let start = edit(T, None, "01", "phone", json!({"color":"#111111"}));
    let gone = json!({"color":"#111111","deletedAt":""});
    let deleted = edit(T, Some(&start), "03", "phone", gone);
    assert_eq!(merged(T, &start, &deleted), deleted);
    assert!(conflicts(T, &deleted).is_empty());

    let before = edit(T, Some(&start), "02", "laptop", json!({"color":"#222222"}));
    let after = edit(T, Some(&start), "04", "laptop", json!({"color":"#222222"}));
    assert!(merged(T, &deleted, &before)["deletedAt"].is_string());
    let kept = merged(T, &deleted, &after);
    assert!(kept["deletedAt"].is_null());
    assert_eq!(kept["color"], "#222222");
    let open = conflicts(T, &kept);
    assert_eq!(open[0].unit, DELETION);
    assert_eq!(open[0].choices[0].value, Some(false.into()));

    let mut next = settled(T, &kept, DELETION, &open[0].choices[1].edit)
        .unwrap()
        .unwrap();
    assert!(next["deletedAt"].is_string());
    next["rev"] = json!(revision(&kept) + 1);
    next["updatedAt"] = json!("2026-01-05T00:00:00Z");
    record_settled(T, &kept, &mut next, DELETION);
    assert_eq!(merged(T, &next, &after), next);
    // Bringing it back is an edit that knew of the deletion.
    let back = edit(
        T,
        Some(&deleted),
        "02",
        "laptop",
        json!({"color":"#111111"}),
    );
    assert_eq!(merged(T, &deleted, &back), back);
}

#[test]
fn records_of_earlier_versions_merge_by_time_and_never_ask() {
    let old = row(5, "01", "phone", json!({"color":"#111111","title":"Old"}));
    let laptop = edit(
        T,
        Some(&old),
        "02",
        "laptop",
        json!({"color":"#222222","title":"Old"}),
    );
    assert_eq!(merged(T, &old, &laptop), laptop);
    // An earlier version edits the record: with the history it left in
    // place, or without one.
    let mut aware = laptop.clone();
    aware["rev"] = json!(7);
    aware["updatedBy"] = json!("old phone");
    aware["updatedAt"] = json!("2026-01-01T00:00:00Z");
    aware["title"] = json!("Renamed");
    let joined = merged(T, &laptop, &aware);
    assert_eq!(joined["title"], "Renamed");
    let blind = row(
        6,
        "03",
        "old phone",
        json!({"color":"#333333","title":"Old"}),
    );
    let joined = merged(T, &laptop, &blind);
    assert_eq!(joined["color"], "#333333");
    assert!(conflicts(T, &joined).is_empty());
}

#[test]
fn the_profile_a_new_device_starts_with_gives_way_to_the_persons() {
    let setting = |rev: u64, at: &str, by: &str, value: Value| {
        json!({"key":"academicProfile","value":value,"rev":rev,"updatedBy":by,
               "updatedAt":format!("2026-01-{at}T00:00:00Z")})
    };
    let kind = "academicProfile";
    let seed = json!({"name":"Personal program","gradePath":[],"years":[]});
    let mine = setting(1, "01", "phone", seed.clone());
    let mut edited = setting(2, "02", "phone", {
        let mut value = seed.clone();
        value["name"] = json!("Mine");
        value["admissionYear"] = json!(2025);
        value
    });
    record(kind, Some(&mine), &mut edited);
    let fresh = setting(1, "09", "laptop", seed.clone());
    let joined = merged(kind, &edited, &fresh);
    assert_eq!(joined["value"], edited["value"]);
    // Its own first choice joins the rest of the profile.
    let mut chosen = setting(2, "10", "laptop", {
        let mut value = seed;
        value["teachingPeriods"] = json!([1]);
        value
    });
    record(kind, Some(&fresh), &mut chosen);
    let joined = merged(kind, &edited, &chosen);
    assert_eq!(joined["value"]["name"], "Mine");
    assert_eq!(joined["value"]["admissionYear"], 2025);
    assert_eq!(joined["value"]["teachingPeriods"], json!([1]));
    assert!(conflicts(kind, &joined).is_empty());
}

#[test]
fn fields_that_belong_together_change_together() {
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
    assert_eq!(conflicts(kind, &joined)[0].unit, "when");
    // Two devices that each turned one switch on a new record on keep both.
    let marks = "assignment_marks";
    let pin = edit(
        marks,
        None,
        "01",
        "phone",
        json!({"sourceKey":"s","hidden":false,"pinned":true}),
    );
    let hide = edit(
        marks,
        None,
        "02",
        "laptop",
        json!({"sourceKey":"s","hidden":true,"pinned":false}),
    );
    let joined = merged(marks, &pin, &hide);
    assert_eq!(
        (&joined["hidden"], &joined["pinned"]),
        (&json!(true), &json!(true))
    );
    assert!(conflicts(marks, &joined).is_empty());
}

/// A school site's sheet merges line by line, from the app's text each was
/// written from, even when one device already has a later one.
#[test]
fn site_styles_edited_on_two_devices_merge_by_line() {
    let kind = "preference.siteStyle.lms.css";
    let save = |previous: Option<&Value>, at: &str, by: &str, text: &str, base: &str| {
        let rev = previous.map_or(0, revision) + 1;
        let mut next = json!({"key":kind,"rev":rev,"updatedBy":by,
            "updatedAt":format!("2026-01-{at}T00:00:00Z"),"value":{"text":text,"base":base}});
        record(kind, previous, &mut next);
        next
    };
    let app = "a\nb\nc\nd\ne\n";
    let later = "a\nb\nc\nd\nnew\ne\n";
    let phone = save(None, "01", "phone", "a1\nb\nc\nd\ne\n", app);
    let laptop = save(None, "02", "laptop", "a\nb2\nc\nd\nnew\ne\n", later);
    let both = merged(kind, &phone, &laptop);
    // Lines that touch are one place to a line merge, as they are to git.
    assert_eq!(conflicts(kind, &both).len(), 1);
    let laptop = save(None, "02", "laptop", "a\nb\nc2\nd\nnew\ne\n", later);
    let both = merged(kind, &phone, &laptop);
    assert_eq!(both["value"]["text"], "a1\nb\nc2\nd\nnew\ne\n");
    assert_eq!(both["value"]["base"], later);
    assert!(conflicts(kind, &both).is_empty());

    // The same line changed twice: the newer is in use, and either whole
    // text can be kept.
    let a = save(Some(&both), "03", "phone", "a3\nb\nc2\nd\nnew\ne\n", later);
    let b = save(
        Some(&both),
        "04",
        "laptop",
        "a4\nb\nc2\nd\nnew\ne4\n",
        later,
    );
    let joined = merged(kind, &a, &b);
    assert_eq!(joined["value"]["text"], "a4\nb\nc2\nd\nnew\ne4\n");
    let open = conflicts(kind, &joined);
    assert_eq!(open[0].choices.len(), 2);
    let other = open[0].choices[1].value.clone().unwrap();
    assert_eq!(other["text"], "a3\nb\nc2\nd\nnew\ne4\n");
}

/// Four devices that edit, delete and merge in any order end with the same
/// record once each has met every other's.
#[test]
fn any_order_of_merges_converges() {
    let mut random = 7u64;
    let mut next = move |below: u64| {
        random = random
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (random >> 33) % below
    };
    for _ in 0..400 {
        let start = if next(2) == 0 {
            edit(T, None, "01", "p", json!({"color":"#0","title":"0"}))
        } else {
            row(3, "01", "p", json!({"color":"#0","title":"0"}))
        };
        let mut copies = vec![start; 4];
        for step in 0..12 {
            let i = next(4) as usize;
            if next(3) == 0 {
                let j = next(4) as usize;
                copies[i] = merge(T, &copies[i], &copies[j]);
                continue;
            }
            let mut content = copies[i].clone();
            for stamp in ["id", "rev", "updatedAt", "updatedBy", "deletedAt"] {
                content.as_object_mut().unwrap().remove(stamp);
            }
            match next(5) {
                0 => content["color"] = json!(format!("#{step}")),
                1 => content["title"] = json!(format!("{step}")),
                2 => content["extraClasses"] = json!([format!("d{}", next(3))]),
                3 => drop(content.as_object_mut().unwrap().remove("title")),
                _ => content["deletedAt"] = json!(""),
            }
            let day = format!("{:02}", 1 + next(28));
            let previous = copies[i].clone();
            copies[i] = edit(T, Some(&previous), &day, ["a", "b", "c", "d"][i], content);
        }
        // Two rounds in different orders, as uploads through one cloud do.
        for order in [[0, 1, 2, 3], [3, 1, 0, 2]] {
            let mut cloud = copies[order[0]].clone();
            for i in order {
                cloud = merge(T, &cloud, &copies[i]);
                copies[i] = cloud.clone();
            }
        }
        for i in 0..4 {
            copies[i] = merge(T, &copies[i], &copies[2]);
        }
        assert!(
            copies.windows(2).all(|pair| pair[0] == pair[1]),
            "{copies:#?}"
        );
    }
    // The same for texts, whose merges are edits of their own.
    let kind = "preference.siteStyle.lms.css";
    for _ in 0..200 {
        let mut copies: Vec<Option<Value>> = vec![None; 4];
        for step in 0..12 {
            let (i, j) = (next(4) as usize, next(4) as usize);
            if let (0, Some(mine), Some(theirs)) = (next(3), &copies[i], &copies[j]) {
                copies[i] = Some(merge(kind, mine, theirs));
                continue;
            }
            let held = copies[i].clone();
            let text = held
                .as_ref()
                .map_or("a\nb\nc\nd\n", |row| text(&row["value"], "text"));
            let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
            let line = next(lines.len() as u64) as usize;
            lines[line] = format!("{line}:{step}");
            let mut row = json!({"key":kind,"rev":held.as_ref().map_or(0, revision) + 1,
                "updatedBy":format!("device {i}"),
                "updatedAt":format!("2026-01-{:02}T00:00:00Z", 1 + next(28)),
                "value":{"text":lines.join("\n") + "\n","base":"a\nb\nc\nd\n"}});
            record(kind, held.as_ref(), &mut row);
            copies[i] = Some(row);
        }
        let mut copies: Vec<Value> = copies.into_iter().flatten().collect();
        for _ in 0..3 {
            let mut cloud = copies[0].clone();
            for copy in &mut copies {
                cloud = merge(kind, &cloud, copy);
                *copy = cloud.clone();
            }
        }
        let last = copies.last().cloned().unwrap();
        for copy in &copies {
            assert_eq!(merge(kind, copy, &last), last);
        }
    }
}
