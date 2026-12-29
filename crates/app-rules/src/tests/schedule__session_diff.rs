//! Normalized user/course rules. The separate catalog test reads real
//! offerings through the same adapter the timetable uses.
use super::*;
use crate::error::Coded;
use crate::rooms::Rooms;
use crate::workspace::periods::default_teaching_periods;
use serde_json::{json, Value};

const COURSE: &str = "my-course";
fn at(day: u32) -> Slot {
    Slot {
        date: NaiveDate::from_ymd_opt(2026, 4, day).unwrap(),
        time: Time::Periods([3, 4]),
    }
}
fn published(slot: Slot, room: &str) -> Feed {
    Feed {
        slot,
        source: Source::Derived,
        facts: Some(Published {
            room: Input::Value(Some(room.into())),
            ..Published::default()
        }),
    }
}
fn base(rows: impl IntoIterator<Item = Feed>) -> Base {
    Base::fold(
        COURSE,
        &default_teaching_periods(),
        &Rooms::default(),
        Availability::Complete,
        rows,
    )
    .unwrap()
}
fn series(days: &[u32]) -> Base {
    base(days.iter().map(|&day| published(at(day), "initial")))
}
fn reference(slot: Slot) -> EditRef {
    EditRef {
        course: COURSE.into(),
        original: slot,
        added: false,
    }
}
/// The published lesson at `slot`, as the person's layer names it.
fn lesson(slot: Slot) -> Target {
    Target { slot, added: false }
}
fn empty() -> UserEdits {
    UserEdits::empty(COURSE)
}
fn change(b: &Base, u: &UserEdits, s: Slot, draft: Draft) -> UserEdits {
    let form = b.open(u, &reference(s)).unwrap();
    u.change(&form, draft).unwrap()
}
fn room(s: &str) -> Draft {
    Draft {
        room: Edit::Set(Some(s.into())),
        ..Draft::default()
    }
}
/// The rows a device stores for the person's layer `u`: each new record
/// under an id of that device's, as the store gives every record its own.
fn stored(u: &UserEdits, device: &str) -> Vec<Value> {
    u.records()
        .iter()
        .map(|(id, record)| {
            let id = id
                .strip_prefix("draft:")
                .map_or_else(|| id.clone(), |n| format!("{device}-{n}"));
            record_row(COURSE, &id, record).unwrap()
        })
        .collect()
}
/// The layer the rows of every device make once synced: records of distinct
/// ids sit side by side, and each unit is the one written last.
fn synced(devices: &[Vec<Value>]) -> UserEdits {
    layers(devices.iter().flatten())
        .remove(COURSE)
        .unwrap_or_else(empty)
}
/// What storing `after` over `before` writes and deletes.
fn writes(before: &UserEdits, after: &UserEdits) -> crate::schedule::occurrence::RecordWrites {
    crate::schedule::occurrence::SessionWrite {
        course: COURSE.into(),
        before: before.clone(),
        after: after.clone(),
    }
    .writes()
    .unwrap()
}

/// A room the school spells anew is the room it was, by the published table:
/// it asks nothing of a person who named another, or the same one. Another
/// room does.
#[cfg(rooms_export)]
#[test]
fn rooms_spelled_differently_are_one_room() {
    use crate::rooms::published as table;
    use crate::text::locale::ContentLanguage;
    let rooms = Rooms::new(std::sync::Arc::new(table()), ContentLanguage::Ja);
    let clock = default_teaching_periods();
    let fold = |rows| Base::fold(COURSE, &clock, &rooms, Availability::Complete, rows).unwrap();
    let held_in = |name| fold(vec![published(at(1), name)]);
    let exam_in = |name: &str| Exam {
        date: None,
        time: None,
        room: Some(name.into()),
    };
    let exam_published = |name| {
        let mut feed = published(at(1), "initial");
        let facts = feed.facts.as_mut().unwrap();
        facts.mark = Input::Value(SessionMark::Exam);
        facts.exam = Input::Value(Some(exam_in(name)));
        fold(vec![feed])
    };
    let exam = |name| Draft {
        exam: Edit::Set(Some(exam_in(name))),
        ..Draft::default()
    };
    let asks = |after: &Base, user: &UserEdits| !after.resolve(user).unwrap().conflicts.is_empty();
    for (mine, school, asked) in [
        ("W9-324", "M-374 (H131)", false),
        ("W9-324", "西9号館324", false),
        ("W9-324", "M-143B", true),
    ] {
        let user = change(&held_in("M-374"), &empty(), at(1), room(mine));
        assert_eq!(asks(&held_in(school), &user), asked, "{school}");
        let user = change(&exam_published("M-374"), &empty(), at(1), exam(mine));
        assert_eq!(asks(&exam_published(school), &user), asked, "exam in {school}");
    }
    let twice = fold(vec![published(at(1), "M-374"), published(at(1), "M-374 (H131)")]);
    assert!(!asks(&twice, &empty()));
}

#[test]
fn external_priority_withdrawal_and_unknown_are_distinct() {
    let mut school = published(at(1), "");
    school.source = Source::School;
    school.facts = Some(Published {
        room: Input::Value(None),
        title: Input::Value(Some("name".into())),
        ..Published::default()
    });
    let subscription = Feed {
        source: Source::Subscription,
        slot: at(1),
        facts: Some(Published {
            title: Input::Value(Some("catalog".into())),
            mark: Input::Value(SessionMark::Cancelled),
            ..Published::default()
        }),
    };
    let mut rows = [school, subscription, published(at(1), "default")];
    let lesson = base(rows.clone()).get(at(1)).unwrap().clone();
    assert_eq!(lesson.mark, SessionMark::Cancelled);
    assert_eq!(lesson.room, None);
    assert_eq!(lesson.title.as_deref(), Some("catalog"));
    rows.reverse();
    assert_eq!(base(rows.clone()).get(at(1)), Some(&lesson));
    rows[2].facts = None;
    assert!(base(rows).get(at(1)).is_none());
    let user = change(&series(&[1]), &empty(), at(1), room("mine"));
    let waiting = Base::fold(
        COURSE,
        &default_teaching_periods(),
        &Rooms::default(),
        Availability::Waiting,
        [],
    )
    .unwrap();
    let agenda = waiting.resolve(&user).unwrap();
    assert!(agenda.waiting && agenda.conflicts.is_empty());
    // One source over one time is one lesson. The catalog's own duplicates
    // (5–8 and 7–8, one room, as CSC.T244 lists them) merge into 5–8.
    let periods = |pair| Slot {
        time: Time::Periods(pair),
        ..at(1)
    };
    let listed = base([
        published(periods([5, 8]), "M-156"),
        published(periods([7, 8]), "M-156"),
    ]);
    let a = listed.resolve(&empty()).unwrap();
    assert!(a.conflicts.is_empty());
    assert_eq!(a.sessions.len(), 1);
    assert_eq!(a.sessions[0].shown.when, periods([5, 8]));
    // Rows that state a field differently still show the lesson, with the
    // first row's value, and leave that field for the person.
    let duplicate = base([published(at(1), "first"), published(at(1), "second")]);
    let a = duplicate.resolve(&empty()).unwrap();
    assert_eq!(a.sessions.len(), 1);
    assert_eq!(a.sessions[0].shown.room.as_deref(), Some("first"));
    assert_eq!(a.conflicts[0].issue, Issue::Unsettled([Field::Room].into()));
    // Their own room settles it.
    let settled = change(&duplicate, &empty(), at(1), room("mine"));
    assert!(duplicate.resolve(&settled).unwrap().conflicts.is_empty());
}

#[test]
fn records_that_overlap_in_time_are_one_lesson() {
    // An exam timetable row in clock time over a weekly class in periods,
    // published after the person edited that class (kgtded).
    let clock = |date: Slot, start: &str, end: &str| Slot {
        time: Time::Clock {
            start: start.parse().unwrap(),
            end: end.parse().unwrap(),
        },
        ..date
    };
    let exam_time = clock(at(8), "11:00", "12:00");
    let exam_row = Feed {
        source: Source::Subscription,
        slot: exam_time,
        facts: Some(Published {
            mark: Input::Value(SessionMark::Exam),
            exam: Input::Value(Some(Exam {
                date: None,
                time: Some(exam_time.time),
                room: Some("W9-326".into()),
            })),
            ..Published::default()
        }),
    };
    let title = Draft {
        title: Edit::Set(Some("mine".into())),
        ..Draft::default()
    };
    let user = change(&series(&[1, 8]), &empty(), at(8), title);
    let b = base([
        published(at(1), "initial"),
        published(at(8), "initial"),
        exam_row.clone(),
    ]);
    assert_eq!(b.get(exam_time).unwrap().when, at(8));
    let a = b.resolve(&user).unwrap();
    assert!(a.conflicts.is_empty());
    assert_eq!(a.sessions.len(), 2);
    let exam = &a.sessions[1];
    assert_eq!(exam.reference, reference(at(8)));
    assert_eq!(exam.shown.mark, SessionMark::Exam);
    assert_eq!(exam.shown.when, exam_time);
    assert_eq!(exam.shown.room.as_deref(), Some("W9-326"));
    assert_eq!(exam.shown.title.as_deref(), Some("mine"));
    // A overlaps B and B overlaps C: one lesson, though A and C do not meet.
    let later = Feed {
        source: Source::School,
        slot: clock(at(8), "11:50", "13:00"),
        facts: Some(Published::default()),
    };
    let chained = base([published(at(8), "initial"), exam_row, later]);
    assert_eq!(chained.resolve(&empty()).unwrap().sessions.len(), 1);
}

#[test]
fn a_lesson_added_where_the_published_one_was_moved_away_is_a_second_lesson() {
    // 1/19's class moved to 1/22, then 1/19 added again (ftq4h5): two
    // records, two lessons, both through the resolver.
    let b = series(&[19, 22]);
    let moved = change(
        &b,
        &empty(),
        at(19),
        Draft {
            when: Edit::Set(Slot {
                time: Time::Periods([5, 6]),
                ..at(22)
            }),
            ..Draft::default()
        },
    );
    assert!(b.extra(&empty(), at(19)).is_err());
    let both = moved
        .change(&b.extra(&moved, at(19)).unwrap(), room("again"))
        .unwrap();
    assert_eq!(both.records().len(), 2);
    let a = b.resolve(&both).unwrap();
    assert!(a.conflicts.is_empty());
    let shown: Vec<_> = a
        .sessions
        .iter()
        .map(|s| (s.reference.added, s.shown.when))
        .collect();
    assert_eq!(
        shown,
        [
            (true, at(19)),
            (false, at(22)),
            (
                false,
                Slot {
                    time: Time::Periods([5, 6]),
                    ..at(22)
                }
            ),
        ]
    );
    // Undoing the move brings the published lesson back onto 1/19, where it
    // meets the added one and takes place: a collision, both kept.
    let back = both.put(lesson(at(19)), Delta::default());
    let a = b.resolve(&back).unwrap();
    assert_eq!(a.conflicts[0].issue, Issue::Occupied);
    assert!(a.conflicts[0].reference.added);
}

/// The school publishing the very lesson the person added agrees with them:
/// one lesson shows, the published one, and nothing waits.
#[test]
fn a_lesson_the_school_publishes_where_the_person_added_it_is_one_lesson() {
    let before = series(&[1]);
    let added = empty()
        .change(&before.extra(&empty(), at(2)).unwrap(), room("lab"))
        .unwrap();
    let after = base([published(at(1), "initial"), published(at(2), "lab")]);
    let a = after.resolve(&added).unwrap();
    assert!(a.conflicts.is_empty());
    let on_two: Vec<_> = a
        .sessions
        .iter()
        .filter(|s| s.shown.when == at(2))
        .collect();
    assert_eq!(on_two.len(), 1);
    assert!(on_two[0].source.is_some());
}

#[test]
fn insertion_and_removal_change_position_only_even_after_a_personal_move() {
    let s = at(8);
    let b = series(&[1, 3, 5, 8, 10]);
    let u = change(&b, &empty(), s, room("mine"));
    for (days, n) in [(&[10, 8, 6, 5, 3, 1][..], 4), (&[1, 3, 5, 8, 10][..], 3)] {
        let next = series(days);
        let a = next.resolve(&u).unwrap();
        assert!(a.conflicts.is_empty());
        assert_eq!(a.sessions[n].reference, reference(s));
        assert_eq!(a.sessions[n].shown.room.as_deref(), Some("mine"));
        assert!(std::ptr::eq(a.sessions[n].source.unwrap(), next.get(s).unwrap()));
    }
    let moved = change(
        &b,
        &u,
        s,
        Draft {
            when: Edit::Set(at(11)),
            ..Draft::default()
        },
    );
    let a = b.resolve(&moved).unwrap();
    let last = a.sessions.last().unwrap();
    assert_eq!(last.shown.when, at(11));
    assert_eq!(last.reference, reference(s));
    let revised = change(&b, &moved, s, room("edited again"));
    assert_eq!(revised.len(), 1);
    assert_eq!(revised.undo(&u, &moved).unwrap_err().code(), crate::error::ErrorCode::Conflict);
    assert_eq!(moved.undo(&u, &moved).unwrap(), u);
}

#[test]
fn concurrent_publication_only_reviews_the_touched_field_and_rechecks_the_answer() {
    let b = series(&[1, 3, 5]);
    let form = b.open(&empty(), &reference(at(3))).unwrap();
    let u = empty()
        .change(
            &form,
            Draft {
                mark: Edit::Set(SessionMark::Quiz),
                ..room("mine")
            },
        )
        .unwrap();
    let new = |name: &str| {
        base([
            published(at(2), "new"),
            published(at(3), name),
            published(at(5), "initial"),
        ])
    };
    // The school publishing the person's own room agrees with them: it
    // shows, and nothing waits.
    let same = new("mine");
    let agreed = same.resolve(&u).unwrap();
    assert!(agreed.conflicts.is_empty());
    let mine = agreed
        .sessions
        .iter()
        .find(|s| s.reference.original == at(3));
    assert_eq!(mine.unwrap().shown.room.as_deref(), Some("mine"));
    // Changed again to another room, the two differ: the field waits.
    let n = new("official");
    let a = n.resolve(&u).unwrap();
    let c = &a.conflicts[0];
    assert_eq!(c.issue, Issue::Fields(BTreeSet::from([Field::Room])));
    assert_eq!((c.before, c.after), (Some(at(2)), Some(at(5))));
    assert_eq!(c.prior.room.as_ref().unwrap().base.as_deref(), Some("initial"));
    assert!(new("again")
        .decide(&u, c, Decision::Keep(Field::Room))
        .is_err());
    let keep = n.decide(&u, c, Decision::Keep(Field::Room)).unwrap();
    let follow = n.decide(&u, c, Decision::Follow(Field::Room)).unwrap();
    for (u, expected) in [(&keep, "mine"), (&follow, "official")] {
        let a = n.resolve(u).unwrap();
        assert!(a.conflicts.is_empty());
        assert_eq!(a.sessions[1].shown.mark, SessionMark::Quiz);
        assert_eq!(a.sessions[1].shown.room.as_deref(), Some(expected));
    }
    let same = new("mine");
    assert!(same.resolve(&u).unwrap().conflicts.is_empty());
    assert!(!new("later").resolve(&keep).unwrap().conflicts.is_empty());
    let unrelated = base([
        Feed {
            source: Source::School,
            slot: at(3),
            facts: Some(Published {
                title: Input::Value(Some("new title".into())),
                ..Published::default()
            }),
        },
        published(at(3), "initial"),
    ]);
    let a = unrelated.resolve(&u).unwrap();
    assert!(a.conflicts.is_empty());
    assert_eq!(a.sessions[0].shown.title.as_deref(), Some("new title"));
}

#[test]
fn a_suggestion_cannot_rebind_but_a_single_confirmation_survives_other_changes() {
    let prior = series(&[1, 8, 15]);
    let u = change(&prior, &empty(), at(8), room("mine"));
    let n = series(&[1, 7, 10, 15]);
    let a = n.resolve(&u).unwrap();
    let c = &a.conflicts[0];
    assert_eq!((c.before, c.suggested, c.after), (Some(at(1)), Some(at(7)), Some(at(15))));
    assert!(a
        .sessions
        .iter()
        .all(|s| s.shown.room.as_deref() != Some("mine")));
    let fixed = series(&[1, 7, 12, 15]);
    let chosen = fixed.decide(&u, c, Decision::Attach(at(7))).unwrap();
    assert!(fixed.decide(&u, c, Decision::Attach(at(10))).is_err());
    // The choice is a write like any other: from then on the record names
    // the lesson chosen, read back from the stored rows, and it holds across
    // a later reordering.
    let other = synced(&[stored(&chosen, "A")]);
    let final_base = series(&[1, 4, 7, 15]);
    let a = final_base.resolve(&other).unwrap();
    assert!(a.conflicts.is_empty());
    assert_eq!(a.sessions[2].reference, reference(at(7)));
    assert_eq!(a.sessions[2].shown.room.as_deref(), Some("mine"));
    assert_eq!(change(&final_base, &other, at(7), room("new")).len(), 1);
    let own = fixed
        .decide(
            &u,
            c,
            Decision::Personal(u.changes[&lesson(at(8))].apply(prior.get(at(8)).unwrap().clone())),
        )
        .unwrap();
    assert!(fixed
        .resolve(&own)
        .unwrap()
        .sessions
        .iter()
        .any(|s| s.shown.when == at(8)));
}

#[test]
fn inverse_drafts_collapse_and_synced_clears_keep_old_edits_out() {
    let b = series(&[1, 3]);
    let first = b.open(&empty(), &reference(at(1))).unwrap();
    let removed = empty().hide(&first).unwrap();
    assert_eq!(removed.len(), 1);
    let u = change(
        &b,
        &empty(),
        at(1),
        Draft {
            mark: Edit::Set(SessionMark::Quiz),
            ..room("mine")
        },
    );
    let added = u
        .change(&b.extra(&u, at(2)).unwrap(), room("extra"))
        .unwrap();
    let own = EditRef { added: true, ..reference(at(2)) };
    let gone = added.hide(&b.open(&added, &own).unwrap()).unwrap();
    assert_eq!(gone, u);
    // Taking one's own lesson away deletes its record and writes nothing
    // else, so no copy of it is left to come back.
    let (put, delete) = writes(&added, &gone);
    assert!(put.is_empty());
    assert_eq!(delete.len(), 1);
    assert_eq!(added.records()[&delete[0]].target, Target { slot: at(2), added: true });

    // A sync may leave only a dependent field of the old addition.
    // Adding a class at the same time starts with a new record.
    let mut rows = stored(&added, "other");
    let extra = rows
        .iter_mut()
        .find(|row| row["target"]["added"] == true)
        .unwrap();
    extra.as_object_mut().unwrap().remove("presence");
    let partial = synced(&[rows]);
    assert_eq!(partial, u);
    let new = partial
        .change(&b.extra(&partial, at(2)).unwrap(), Draft::default())
        .unwrap();
    let (put, deleted) = writes(&partial, &new);
    assert_eq!(deleted.len(), 1);
    assert_eq!(put.len(), 1);
    assert!(put[0].0.is_none() && put[0].1.get("room").is_none());
}

#[test]
fn three_devices_keep_independent_changes_and_one_atomic_time_in_every_order() {
    let b = series(&[1]);
    let drafts = [
        room("mine"),
        Draft {
            when: Edit::Set(at(3)),
            mark: Edit::Set(SessionMark::Quiz),
            ..Draft::default()
        },
        Draft {
            when: Edit::Set(Slot {
                time: Time::Periods([7, 8]),
                ..at(4)
            }),
            ..Draft::default()
        },
    ];
    let [a, b, c]: [Vec<Value>; 3] = drafts
        .into_iter()
        .zip(["a", "b", "c"])
        .map(|(d, device)| stored(&change(&b, &empty(), at(1), d), device))
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    for order in [
        [&a, &b, &c],
        [&b, &a, &c],
        [&c, &b, &a],
        [&a, &c, &b],
        [&c, &a, &b],
        [&b, &c, &a],
    ] {
        {
            let user = synced(&order.map(|rows| rows.clone()));
            let d = &user.changes[&lesson(at(1))];
            assert_eq!(d.room.as_ref().unwrap().mine.as_deref(), Some("mine"));
            assert_eq!(d.mark.as_ref().unwrap().mine, SessionMark::Quiz);
            assert_eq!(
                d.when.as_ref().unwrap().mine,
                Slot {
                    time: Time::Periods([7, 8]),
                    ..at(4)
                }
            );
        }
    }
}

/// A record the person's layer could not read is refused at the write and
/// left out of every read (`schedule_problems` names it), never half-read:
/// its lesson, every value in its type, an exam time in order, and an added
/// lesson only on a lesson the person added.
#[test]
fn a_record_the_layer_cannot_read_is_refused() {
    let b = series(&[1]);
    let user = change(&b, &empty(), at(1), room("mine"));
    let row = stored(&user, "A").remove(0);
    assert!(check_record(&row).is_ok());
    assert!(record_from_row(&row).is_ok());
    for (path, value) in [
        ("/target/slot/time/periods", json!([12, 1])),
        ("/target", json!("my-course-weekly-0-2026-04-01")),
        ("/room", json!({"base":"initial","mine":5})),
        ("/presence", json!({"base":false,"mine":true})),
        (
            "/exam",
            json!({"base":null,"mine":{"date":null,"time":{"clock":{"start":"14:00:00","end":"13:00:00"}},"room":null}}),
        ),
    ] {
        let mut bad = row.clone();
        match bad.pointer_mut(path) {
            Some(slot) => *slot = value,
            None => bad[&path[1..]] = value,
        }
        assert!(check_record(&bad).is_err(), "{path}");
        assert!(layers([&bad]).is_empty(), "{path}");
    }
    // A write history an older build left behind is not this revision's:
    // the row reads as written whole.
    let mut stale = row.clone();
    stale["rev"] = json!(5);
    stale["history"]["rev"] = json!(4);
    let (_, _, record) = record_from_row(&stale).unwrap();
    assert!(record.written.is_empty());
}

/// Real template order and period coverage, projected onto a reference week.
/// The earlier addition is the user's, not a claim about the school calendar.
#[test]
#[ignore = "requires an Isct-Data checkout in ISCT_DATA"]
fn actual_2026_meetings_keep_their_edit_when_reordered() {
    use crate::{merge::catalog::catalog_meetings, schedule::occurrence::covering_meetings};
    let folder =
        std::path::PathBuf::from(std::env::var_os("ISCT_DATA").unwrap()).join("courses/2026");
    let clock = default_teaching_periods();
    let mut all = BTreeMap::new();
    for file in std::fs::read_dir(folder).unwrap() {
        let path = file.unwrap().path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let data: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        for course in data["offerings"].as_array().unwrap() {
            let owner = course["id"].as_str().unwrap();
            let raw = catalog_meetings(course, &clock).unwrap();
            let mut slots = vec![];
            for m in covering_meetings(serde_json::from_value(raw).unwrap(), &clock) {
                let slot = Slot {
                    date: at(13).date + chrono::Days::new(u64::from(m.days[0]) - 1),
                    time: Time::Periods([m.periods[0], *m.periods.last().unwrap()]),
                };
                slots.push((slot, m.room));
            }
            slots.sort();
            if let Some(old) = all.insert(owner.to_owned(), slots.clone()) {
                assert_eq!(old, slots);
            }
        }
    }
    let mut checked = 0;
    for (owner, slots) in &all {
        let fold = |rows: Vec<Feed>| {
            Base::fold(owner, &clock, &Rooms::default(), Availability::Complete, rows).unwrap()
        };
        let mut rows: Vec<_> = slots.iter().map(|(s, r)| published(*s, r)).collect();
        let prior = fold(rows.clone());
        rows.reverse();
        let n = fold(rows);
        for &(slot, _) in slots {
            let mut u = UserEdits::empty(owner);
            let key = EditRef {
                course: owner.clone(),
                original: slot,
                added: false,
            };
            let f = prior.open(&u, &key).unwrap();
            u = u.change(&f, room("my edit")).unwrap();
            u = u
                .change(&n.extra(&u, at(12)).unwrap(), Draft::default())
                .unwrap();
            let a = n.resolve(&u).unwrap();
            assert!(a.conflicts.is_empty(), "{owner}");
            assert_eq!(a.sessions.len(), slots.len() + 1, "{owner}");
            let mine: Vec<_> = a
                .sessions
                .iter()
                .filter(|v| v.shown.room.as_deref() == Some("my edit"))
                .map(|v| v.shown.when)
                .collect();
            assert_eq!(mine, vec![slot], "{owner}");
            assert!(a
                .sessions
                .windows(2)
                .all(|pair| pair[0].shown.when.span(&clock).unwrap()
                    <= pair[1].shown.when.span(&clock).unwrap()));
            checked += 1;
        }
    }
    assert!(checked > 0);
    eprintln!("{} offerings, {checked} real meeting projections", all.len());
}

#[test]
fn equal_moves_are_quiet_but_overlapping_replacements_and_competing_moves_need_a_choice() {
    let prior = series(&[1, 8, 15]);
    let u = change(
        &prior,
        &empty(),
        at(8),
        Draft {
            when: Edit::Set(at(10)),
            ..Draft::default()
        },
    );
    let agreed = series(&[1, 10, 12, 15]);
    let a = agreed.resolve(&u).unwrap();
    assert!(a.conflicts.is_empty());
    let at_ten = a.sessions.iter().filter(|s| s.shown.when == at(10));
    assert_eq!(at_ten.count(), 1);
    let occupied = series(&[1, 8, 10, 15]);
    let a = occupied.resolve(&u).unwrap();
    assert_eq!(a.conflicts[0].issue, Issue::Occupied);
    assert!(occupied
        .decide(&u, &a.conflicts[0], Decision::Follow(Field::When))
        .unwrap()
        .is_empty());
    // A lesson that does not take place gives its time to the moved one
    // (kgtded): the exam-week cancellation under a moved exam, or a lesson
    // the person cancelled. The slot then shows the moved lesson alone.
    let exam_week = base([
        published(at(1), "initial"),
        published(at(8), "initial"),
        Feed {
            source: Source::School,
            slot: at(10),
            facts: Some(Published {
                mark: Input::Value(SessionMark::Cancelled),
                ..Published::default()
            }),
        },
        published(at(15), "initial"),
    ]);
    let cancelled_by_person = change(
        &occupied,
        &u,
        at(10),
        Draft {
            mark: Edit::Set(SessionMark::Cancelled),
            ..Draft::default()
        },
    );
    for (b, user) in [(&exam_week, &u), (&occupied, &cancelled_by_person)] {
        let a = b.resolve(user).unwrap();
        assert!(a.conflicts.is_empty());
        let shown: Vec<_> = a
            .sessions
            .iter()
            .map(|s| (s.reference.original, s.shown.when))
            .collect();
        assert_eq!(shown, vec![(at(1), at(1)), (at(8), at(10)), (at(15), at(15))]);
    }
    // A published time that overlaps the original is the same lesson: the
    // school changed its time under the person's move (kgtded).
    let widened = base([
        published(at(1), "initial"),
        published(
            Slot {
                time: Time::Periods([3, 6]),
                ..at(8)
            },
            "initial",
        ),
        published(at(15), "initial"),
    ]);
    assert_eq!(
        widened.resolve(&u).unwrap().conflicts[0].issue,
        Issue::Fields([Field::When].into())
    );
    let new = Slot {
        time: Time::Periods([5, 6]),
        ..at(8)
    };
    let published_move = |name: &str| {
        base([
            published(at(1), "initial"),
            published(new, name),
            published(at(15), "initial"),
        ])
    };
    let changed = published_move("changed");
    let n = published_move("latest");
    let c = &changed.resolve(&u).unwrap().conflicts[0];
    assert_eq!(c.suggested, Some(new));
    // Attached to the lesson the school moved, the person's own move holds.
    let chosen = n.decide(&u, c, Decision::Attach(new)).unwrap();
    let a = n.resolve(&chosen).unwrap();
    assert!(a.conflicts.is_empty());
    assert_eq!(a.sessions[1].shown.when, at(10));
    assert_eq!(a.sessions[1].shown.room.as_deref(), Some("latest"));
    let mut collide = change(
        &prior,
        &u,
        at(15),
        Draft {
            when: Edit::Set(at(10)),
            ..Draft::default()
        },
    );
    let a = prior.resolve(&collide).unwrap();
    assert_eq!(a.conflicts.len(), 2);
    collide = prior
        .decide(&collide, &a.conflicts[1], Decision::Follow(Field::When))
        .unwrap();
    assert!(prior.resolve(&collide).unwrap().conflicts.is_empty());
}
