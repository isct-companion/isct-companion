//! Remove with occurrence/lessons/legacy.rs and converted.rs. Converting
//! before or after a cloud merge must give the same timetable (7crxyp).

use super::*;
use lesson_plan::ClassStatus;
use occurrence::SessionMark::{Cancelled, Class};

#[derive(Clone, Copy, Debug)]
enum OldEdit {
    Room,
    Quiz,
    Uncancel,
    DeleteChange,
    Earlier,
    Wednesday,
    Longer,
    ToWednesday,
    Friday,
    QuizOff,
    DropDate,
    MarkExtra(SessionMark),
}

use OldEdit::*;

impl OldEdit {
    /// Stamp the same edit the same way in the exhaustive pairs and random histories.
    fn apply(self, doc: &mut Value, at: &str, device: &str) -> bool {
        let (table, key) = match self {
            Room | Quiz | Uncancel | DeleteChange => ("schedule_overrides", Some("-weekly-")),
            MarkExtra(_) | QuizOff => ("schedule_overrides", Some("-extra-")),
            DropDate => ("course_overrides", None),
            Earlier | Wednesday | Longer | ToWednesday | Friday => ("manual_courses", None),
        };
        let rows = doc["tables"][table].as_array_mut().unwrap();
        let mut matches = rows.iter_mut().filter(|row| {
            key.is_none_or(|part| row["targetKey"].as_str().is_some_and(|k| k.contains(part)))
        });
        let row = matches.next().expect("missing old row");
        assert!(matches.next().is_none(), "ambiguous {table} row");
        if !row["deletedAt"].is_null() && matches!(self, DeleteChange | QuizOff) {
            return false;
        }
        let prior = row.clone();
        row.as_object_mut().unwrap().remove("deletedAt");
        match self {
            Room => row["room"] = json!("Studio 3"),
            Quiz => row["mark"] = json!("quiz"),
            MarkExtra(mark) => row["mark"] = json!(mark),
            Uncancel => {
                row.as_object_mut().unwrap().remove("mark");
            }
            DeleteChange | QuizOff => row["deletedAt"] = json!(at),
            Earlier => {
                let mut early = row["meetings"][0].clone();
                early["startTime"] = json!("07:00");
                early["endTime"] = json!("08:40");
                row["meetings"].as_array_mut().unwrap().insert(0, early);
            }
            Wednesday | Friday => {
                let mut other = row["meetings"][0].clone();
                let day = if matches!(self, Wednesday) { 3 } else { 5 };
                other["days"] = json!([day]);
                row["meetings"].as_array_mut().unwrap().push(other);
            }
            Longer => row["meetings"][0]["endTime"] = json!("12:25"),
            ToWednesday => row["meetings"][0]["days"] = json!([3]),
            DropDate => row["extraClasses"] = json!([]),
        }
        old_version::edit(table, &prior, row, at, device)
    }
}

#[derive(Clone, Copy)]
enum Device {
    A,
    B,
}

/// A device that upgrades holding `old`.
pub(super) fn upgraded(old: &Value) -> WorkspaceService {
    let device = service("seminar");
    receive_old_copy(&device.store, old).unwrap();
    device
}

fn branch(base: &Value, device: Device, edits: &[OldEdit]) -> Value {
    let mut doc = base.clone();
    let mut time =
        chrono::DateTime::parse_from_rfc3339(base["exportedAt"].as_str().unwrap()).unwrap();
    let (device, ms) = match device {
        Device::A => ("A", 1),
        Device::B => ("B", 2),
    };
    let step = chrono::TimeDelta::milliseconds(ms);
    for edit in edits {
        time += step;
        let at = time.to_rfc3339();
        doc["exportedAt"] = json!(at);
        assert!(edit.apply(&mut doc, &at, device), "{edit:?}");
    }
    doc
}

/// One device takes the last change of a lesson back; the other then
/// adds a meeting on another day. The change stays taken back.
#[test]
fn a_meeting_added_after_a_removal_does_not_bring_the_change_back() {
    let (source, key, _) = device_with_old_change(json!({"mark":"cancelled"}));
    let base = old_version::copy_of(&source);
    let a = branch(&base, Device::A, &[DeleteChange]);
    let b = branch(&base, Device::B, &[Wednesday]);
    for view in conversions(&a, &b) {
        assert_day(&day(&view, &key), Class, "Studio");
    }
}

const EXTRA: &str = "2026-04-14";

fn added_seminar() -> (WorkspaceService, String) {
    let (source, id, _) = device_with_seminar();
    source
        .store
        .put_user_record(
            "course_overrides",
            json!({"courseId":id,"sourceKey":id,"extraClasses":[EXTRA]}),
        )
        .unwrap();
    (source, id)
}

fn mark_old_date(source: &WorkspaceService, id: &str) -> Value {
    old_change(
        source,
        json!({"targetKey":format!("{id}-extra-{EXTRA}"),"targetKind":"course","hidden":false,"mark":"quiz"}),
    );
    old_version::copy_of(source)
}

fn extra(view: &ReadBack, id: &str) -> (Vec<(String, ClassStatus)>, usize) {
    let lessons = week_lessons(view, "2026-04-13");
    let shown = lesson_plan::course_classes(&view.workspace, &view.school, id)
        .unwrap()
        .into_iter()
        .filter(|c| c.date == EXTRA)
        .map(|c| {
            let block = lessons
                .iter()
                .find(|b| b.date == EXTRA && c.keys.contains(&b.key))
                .unwrap();
            (block.start_time.clone(), c.status)
        })
        .collect();
    (shown, reviews(view).len())
}

// An older cloud copy contains only the old rows. Apply it after this
// device has already converted its own copy, as an upgrade on pull does.
fn pull_old(device: &WorkspaceService, mut doc: Value) -> ReadBack {
    assert_eq!(
        doc["tables"]
            .as_object_mut()
            .unwrap()
            .remove("session_records"),
        Some(json!([]))
    );
    doc["schemaVersion"] = json!(9);
    app_rules::workspace::backup::validate_sync_document(&doc).unwrap();
    receive_old_copy(&device.store, &doc).unwrap();
    device.read_back().unwrap()
}

#[test]
fn a_quiz_saved_before_upgrade_finds_its_already_converted_date() {
    let (source, id) = added_seminar();
    let local = old_version::copy_of(&source);
    let cloud = mark_old_date(&source, &id);
    let b = upgraded(&local);
    let expected = (vec![("08:50".into(), ClassStatus::Quiz)], 0);
    assert_eq!(extra(&pull_old(&b, cloud.clone()), &id), expected);
    let c = replica_of(&b);
    assert_eq!(extra(&pull_old(&c, cloud), &id), expected);
}

/// Deleting a date removes its quiz both when devices convert separately
/// and when a device learns of the deletion from a pre-upgrade backup.
#[test]
fn a_quiz_on_an_added_date_taken_out_goes_with_the_date() {
    let (a, id) = added_seminar();
    let old = mark_old_date(&a, &id);
    let overlay = &old["tables"]["course_overrides"][0];
    a.store
        .put_user_record(
            "course_overrides",
            json!({"id":overlay["id"],"courseId":id,"sourceKey":id,"extraClasses":[]}),
        )
        .unwrap();
    let removed = old_version::copy_of(&a);
    convert(&a);
    let b = upgraded(&old);
    assert_eq!(extra(&b.read_back().unwrap(), &id).0.len(), 1);
    let mut views = vec![a.read_back().unwrap()];
    views.extend(sync_three(&a, &b));
    let late = upgraded(&old);
    views.push(pull_old(&late, removed));
    for view in views {
        assert_eq!(extra(&view, &id), (vec![], 0));
    }
    let add = WorkspaceIntent::EditClassDays {
        course_id: id.clone(),
        draft: lesson_plan::ClassDayDraft {
            add: vec![EXTRA.into()],
            ..Default::default()
        },
    };
    let expected = (vec![("08:50".into(), ClassStatus::Added)], 0);
    assert_eq!(extra(&mutate(&late, add), &id), expected);
    assert_eq!(extra(&merged_on_a_third_device(&late, &a), &id), expected);
}

// The same Tuesday addition was inferred from different Monday times.
// Each choice has to remain a personal quiz after the other copy returns.
#[test]
fn an_ambiguous_added_date_offers_its_own_times() {
    let (source, id) = added_seminar();
    let old = mark_old_date(&source, &id);
    let early = branch(&old, Device::A, &[Earlier]);
    let a = upgraded(&early);
    let b = upgraded(&old);
    sync(&a.store, &b.store);
    let merged = b;
    for start in ["07:00", "08:50"] {
        let device = replica_of(&merged);
        let view = device.read_back().unwrap();
        let reviews = reviews(&view);
        assert_eq!(reviews.len(), 1);
        let choices: Vec<_> = reviews[0]
            .candidates
            .iter()
            .map(|c| (c.date.as_str(), c.start_time.as_str()))
            .collect();
        assert_eq!(choices, [(EXTRA, "07:00"), (EXTRA, "08:50")]);
        attach_waiting_change(&device, start);
        sync(&merged.store, &device.store);
        let result = merged_on_a_third_device(&device, &a);
        assert_eq!(extra(&result, &id), (vec![(start.into(), ClassStatus::Quiz)], 0));
    }
}

fn keep_monday(a: &WorkspaceService, key: &str) -> Day {
    let expected = day(&keep_waiting_change(a), key);
    assert_day(&expected, Class, "Studio 2");
    expected
}

/// One device keeps a waiting old change as the person's own lesson;
/// the other, on the old version, adds a Friday meeting, then converts.
/// The person's choice holds over the lesson the conversion works out.
#[test]
fn a_lesson_kept_as_ones_own_holds_over_a_later_conversion() {
    let (source, key, _) = device_with_old_change(json!({"room":"Studio 2"}));
    let mut row = source.store.user_rows("manual_courses").unwrap()[0].clone();
    row["meetings"][0]["days"] = json!([3]);
    let mut row = source.store.put_user_record("manual_courses", row).unwrap();
    let base = old_version::copy_of(&source);
    let a = upgraded(&base);
    let expected = keep_monday(&a, &key);
    let control = upgraded(&base);
    assert_eq!(day(&merged_on_a_third_device(&a, &control), &key), expected);

    let mut friday = row["meetings"][0].clone();
    friday["days"] = json!([5]);
    row["meetings"].as_array_mut().unwrap().push(friday);
    source.store.put_user_record("manual_courses", row).unwrap();
    let b = upgraded(&old_version::copy_of(&source));
    let merged = merged_on_a_third_device(&a, &b);
    assert_eq!(day(&merged, &key), expected);
}

/// Converting the merged copy and merging the converted copies on a
/// third device must agree for every pair of old edits (slotledger 7crxyp).
fn conversions(a: &Value, b: &Value) -> [ReadBack; 2] {
    [
        upgraded(&old_version::merge(a, b)).read_back().unwrap(),
        merged_on_a_third_device(&upgraded(a), &upgraded(b)),
    ]
}

fn check_pairs<T: PartialEq + std::fmt::Debug>(
    base: &Value,
    edits: &[&[OldEdit]],
    read: impl Fn(&ReadBack) -> T,
) {
    let mut differ = Vec::new();
    for left in edits {
        let a = branch(base, Device::A, left);
        for right in edits {
            let b = branch(base, Device::B, right);
            let [expected, got] = conversions(&a, &b).each_ref().map(&read);
            if got != expected {
                differ
                    .push(format!("{left:?} / {right:?}: separate {got:?}, together {expected:?}"));
            }
        }
    }
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}

#[test]
fn every_pair_of_old_edits_to_a_change_converts_alike_in_any_order() {
    let (source, key, _) = device_with_old_change(json!({"mark": "cancelled", "room": "Studio 2"}));
    check_pairs(
        &old_version::copy_of(&source),
        &[
            &[],
            &[Room],
            &[Quiz],
            &[Uncancel],
            &[DeleteChange],
            &[Wednesday],
            &[Longer],
        ],
        |view| {
            let shown = day(view, &key);
            // Identical missing marks on both replicas are still invalid.
            assert!(shown.lessons.iter().all(|lesson| lesson.mark.is_some()), "{shown:?}");
            shown
        },
    );
}

#[test]
fn every_pair_of_old_edits_to_an_added_date_converts_alike_in_any_order() {
    let (source, id) = added_seminar();
    let cancel = MarkExtra(SessionMark::Cancelled);
    check_pairs(
        &mark_old_date(&source, &id),
        &[
            &[],
            &[cancel],
            &[cancel, MarkExtra(SessionMark::Quiz)],
            &[QuizOff],
            &[DropDate],
        ],
        |view| extra(view, &id),
    );
}

/// Random histories of the conversion (slotledger `7crxyp`, `h2k8tb`):
/// three devices start from one old copy (a cancellation with a room on
/// Monday's class, and a date added on Tuesday with a quiz), then edit on
/// the old version, upgrade, edit on the new version, sync and reopen in
/// a random order. Then every device upgrades and they sync until done,
/// in two different orders. Failures are shrunk for diagnosis.
mod random {
    use super::*;
    use proptest::prelude::*;

    #[derive(Clone, Copy, Debug)]
    enum NewKind {
        /// A mark on the Monday lesson `0` or on Tuesday's `1`, the n-th
        /// lesson that day.
        Mark(SessionMark, bool, usize),
        Room(bool, usize),
        Decide(Choice),
    }

    #[derive(Clone, Copy, Debug)]
    enum Choice {
        Suggested,
        Personal,
        Discard,
    }

    fn new_kind() -> impl Strategy<Value = NewKind> {
        let mark = prop_oneof![
            Just(SessionMark::Quiz),
            Just(Class),
            Just(SessionMark::Cancelled),
            Just(SessionMark::Exam)
        ];
        prop_oneof![
            (mark, any::<bool>(), 0..2usize).prop_map(|(m, t, n)| NewKind::Mark(m, t, n)),
            (any::<bool>(), 0..2usize).prop_map(|(t, n)| NewKind::Room(t, n)),
            (0..3u8).prop_map(|i| NewKind::Decide(
                [Choice::Suggested, Choice::Personal, Choice::Discard][usize::from(i)]
            )),
        ]
    }

    fn old_kind() -> impl Strategy<Value = OldEdit> {
        prop_oneof![
            Just(Room),
            Just(Quiz),
            Just(Uncancel),
            Just(DeleteChange),
            Just(Earlier),
            Just(Wednesday),
            Just(Longer),
            Just(ToWednesday),
            Just(Friday),
            Just(QuizOff),
            Just(DropDate),
        ]
    }

    fn base() -> &'static Value {
        static BASE: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
        BASE.get_or_init(|| {
            let (source, _, _) =
                device_with_old_change(json!({"mark": "cancelled", "room": "Studio 2"}));
            let id = id_where(&source.read_back().unwrap(), "title", "Seminar");
            source
                .store
                .put_user_record(
                    "course_overrides",
                    json!({"courseId":id,"sourceKey":id,"extraClasses":[EXTRA]}),
                )
                .unwrap();
            mark_old_date(&source, &id)
        })
    }

    type Seen = (Day, Vec<occurrence::SessionReview>);
    fn look(view: &ReadBack) -> Seen {
        use app_rules::workspace::records::{array, visible};
        for row in array(&view.workspace, "sessionRecords")
            .iter()
            .filter(|row| visible(row))
        {
            app_rules::schedule::session_diff::record_from_row(row).unwrap();
        }
        let waiting = reviews(view);
        (Day::read(week_lessons(view, "2026-04-13"), waiting.len()), waiting)
    }

    /// One edit of the new version, on what the device shows; a refused
    /// one changes nothing.
    fn new_edit(device: &WorkspaceService, kind: NewKind) {
        let view = device.read_back().unwrap();
        let lesson = |tuesday: bool, n: usize| {
            let date = if tuesday { EXTRA } else { "2026-04-13" };
            let shown = week_lessons(&view, "2026-04-13")
                .into_iter()
                .filter(|o| o.date == date)
                .collect::<Vec<_>>();
            (!shown.is_empty()).then(|| shown[n % shown.len()].key.clone())
        };
        let result = match kind {
            NewKind::Mark(mark, tuesday, n) => {
                lesson(tuesday, n).map(|key| device.apply(mark_intent(&key, mark)))
            }
            NewKind::Room(tuesday, n) => {
                lesson(tuesday, n).map(|key| set_room(device, &key, "Studio 4", RoomScope::Once))
            }
            NewKind::Decide(how) => reviews(&view).first().map(|review| {
                let decision = match (how, &review.suggested) {
                    (Choice::Suggested, Some(to)) => attach(to),
                    (Choice::Personal, _) => SessionDecision::Personal,
                    _ => SessionDecision::Discard,
                };
                device.apply(decision_intent(review, decision))
            }),
        };
        if let Some(Err(err)) = result {
            assert!(
                matches!(
                    err,
                    DataError::Conflict(_)
                        | DataError::InvalidInput(_)
                        | DataError::ExamUnavailable
                ),
                "{err:?}"
            );
            assert_eq!(look(&view), look(&device.read_back().unwrap()));
        }
    }

    proptest! {
        #![proptest_config(replicas::config())]

        #[test]
        fn any_history_converges_on_one_timetable(
            history in proptest::collection::vec(replicas::step(old_kind(), new_kind()), 0..10),
            next in (0..replicas::DEVICES, new_kind()),
        ) {
            replicas::Migration { old: OldEdit::apply, edit: new_edit, read: look }
                .check(base(), history, next);
        }
    }
}

fn convert(device: &WorkspaceService) {
    device
        .store
        .convert_legacy_sessions(store::WorkspaceChangeSource::Scheduler)
        .unwrap();
}
fn old_change(device: &WorkspaceService, row: Value) {
    device
        .store
        .put_user_record("schedule_overrides", row)
        .unwrap();
}
fn assert_day(day: &Day, mark: SessionMark, room: &str) {
    assert_eq!((day.lessons.len(), day.waiting), (1, 0), "{day:?}");
    let lesson = &day.lessons[0];
    assert_eq!(
        (lesson.start_time.as_str(), lesson.mark, lesson.room.as_str()),
        ("08:50", Some(mark), room)
    );
}

/// A session change of the old format becomes a session record on its
/// own, as an ordinary edit, and the old row goes (slotledger `7crxyp`):
/// the class shows the same before and after, and a second pass writes
/// nothing.
#[test]
fn old_session_changes_become_records_once() {
    let (service, course_id, _) = device_with_seminar();
    let saved = service.read_back().unwrap();

    use app_rules::schedule::lesson_plan::ClassStatus;
    let status = |snapshot: &ReadBack, date: &str| {
        lesson_plan::course_classes(&snapshot.workspace, &snapshot.school, &course_id)
            .unwrap()
            .into_iter()
            .find(|class| class.date == date)
            .map(|class| class.status)
    };
    let first = lesson_plan::course_classes(&saved.workspace, &saved.school, &course_id).unwrap()
        [0]
    .clone();
    old_change(
        &service,
        json!({"targetKey":first.keys[0],"targetKind":"course","mark":"cancelled","hidden":false}),
    );
    convert(&service);
    let after = service.read_back().unwrap();
    assert_eq!(status(&after, &first.date), Some(ClassStatus::Cancelled));
    let records: Vec<_> = rows(&after.workspace, "sessionRecords")
        .unwrap()
        .filter(|row| is_live(row))
        .collect();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0]["courseId"], course_id.as_str());
    assert_eq!(records[0]["mark"]["mine"], "cancelled");
    assert!(!rows(&after.workspace, "scheduleOverrides")
        .unwrap()
        .any(is_live));
    convert(&service);
    assert_eq!(service.read_back().unwrap().seq, after.seq);
}

/// Two devices hold the same old cancellation of the seminar's second
/// lesson. One converts it and marks the lesson `new_mark`; the other
/// converts it later, offline of that. Both conversions are one record, as
/// old as the cancellation, so the person's newer mark holds on every device,
/// a class running again (which takes the record away) included.
#[test]
fn a_later_conversion_keeps_the_newer_mark() {
    for (new_mark, expected) in [
        (SessionMark::Quiz, Some(SessionMark::Quiz)),
        (SessionMark::Class, Some(SessionMark::Class)),
    ] {
        let (a, key, _) = device_with_old_change(json!({"mark": "cancelled"}));
        let old = old_version::copy_of(&a);
        let a = upgraded(&old_version::copy_of(&a));
        let actual = shown_on(&mutate(&a, mark_intent(&key, new_mark)), &key)[0].mark;
        assert_eq!(actual, expected);
        let b = upgraded(&old);
        let a_doc = a.store.export_document().unwrap();
        let b_doc = b.store.export_document().unwrap();
        assert_eq!(
            a_doc["tables"]["session_records"][0]["id"],
            b_doc["tables"]["session_records"][0]["id"],
            "two conversions of one old change are two records"
        );
        let views = sync_three(&a, &b);
        let marks: Vec<_> = views
            .iter()
            .map(|view| shown_on(view, &key)[0].mark)
            .collect();
        assert_eq!(marks, vec![expected; 3], "a later conversion overrode the newer {new_mark:?}");
    }
}

/// The old format drew a weekly class on a day teaching another weekday's
/// timetable only because the person marked it as running. Converted, it
/// is a lesson of their own, and still shows.
#[test]
fn a_class_marked_running_on_a_replacement_day_stays_after_conversion() {
    let (a, id, _) = device_with_seminar();
    let date = "2026-05-18";
    mutate(
        &a,
        WorkspaceIntent::SaveCalendarException {
            draft: json!({"date":date,"type":"replacement","replacementDay":2,"label":"Tuesday classes"}),
            editing: None,
        },
    );
    let key = format!("{id}-weekly-0-{date}");
    assert!(shown_on(&a.read_back().unwrap(), &key).is_empty());
    old_change(&a, json!({"targetKey":key,"targetKind":"course","mark":"class","hidden":false}));
    convert(&a);
    let read = a.read_back().unwrap();
    let after = shown_on(&read, &key);
    assert_eq!(after.len(), 1, "a class vanished during conversion");
    assert_eq!(after[0].mark, Some(occurrence::SessionMark::Class));
    assert_eq!(after[0].start_time, "08:50");
    assert!(!rows(&read.workspace, "scheduleOverrides")
        .unwrap()
        .any(is_live));
}

/// A class date the person added, with a quiz, where a class they moved
/// from Monday now stands too. Converted, the added date stays theirs, quiz
/// and all, and the two lessons in one slot wait for the person.
#[test]
fn an_added_date_a_moved_class_also_holds_waits_for_the_person() {
    let (a, id, _) = device_with_seminar();
    let date = "2026-04-14";
    let old_key = format!("{id}-extra-{date}");
    a.store
        .put_user_record(
            "course_overrides",
            json!({"courseId":id,"sourceKey":id,"extraClasses":[date]}),
        )
        .unwrap();
    old_change(
        &a,
        json!({"targetKey":old_key,"targetKind":"course","mark":"quiz","hidden":false}),
    );
    old_change(
        &a,
        json!({"targetKey":format!("{id}-weekly-0-2026-04-13"),"targetKind":"course","date":date,"hidden":false}),
    );
    convert(&a);
    let current = a.read_back().unwrap();
    // The added date and its quiz are records of one lesson of the person's.
    let added: Vec<_> = rows(&current.workspace, "sessionRecords")
        .unwrap()
        .filter(|r| {
            is_live(r) && r["target"]["added"] == true && r["target"]["slot"]["date"] == date
        })
        .collect();
    assert!(added.iter().any(|r| r["presence"]["mine"] == true), "the added date was lost");
    assert!(added.iter().any(|r| r["mark"]["mine"] == "quiz"), "its quiz was lost");
    assert!(!rows(&current.workspace, "scheduleOverrides")
        .unwrap()
        .any(is_live));
    let waiting = reviews(&current);
    assert!(waiting
        .iter()
        .all(|r| r.issue == occurrence::SessionIssue::Occupied));
    assert_eq!(waiting.len(), 2);
}

/// The seminar's second lesson with an old-format change `change` stored,
/// as an older version saved it: the device, the lesson's key and the old
/// change's key.
fn device_with_old_change(change: Value) -> (WorkspaceService, String, String) {
    let (device, id, key) = device_with_seminar();
    let saved = device.read_back().unwrap();
    let class =
        lesson_plan::course_classes(&saved.workspace, &saved.school, &id).unwrap()[1].clone();
    let old_key = format!("{id}-weekly-0-{}", class.date);
    let mut row = json!({"targetKey": old_key, "targetKind": "course", "hidden": false});
    row.as_object_mut()
        .unwrap()
        .extend(change.as_object().unwrap().clone());
    old_change(&device, row);
    (device, key, old_key)
}

/// Two devices hold an old cancellation, with a room. One takes the
/// cancellation back while still on the old version, by clearing it (the
/// room stays) or, with nothing else left, by deleting the old change; then
/// it converts. The other converts its copy later. Every device shows the
/// class running, as the person last left it.
#[test]
fn a_cancellation_taken_back_before_converting_stays_taken_back() {
    for (deleted, room) in [(true, "Studio"), (false, "Studio 2")] {
        let change = if deleted {
            json!({"mark": "cancelled"})
        } else {
            json!({"mark": "cancelled", "room": "Studio 2"})
        };
        let (a, key, old_key) = device_with_old_change(change);
        let old = old_version::copy_of(&a);
        if deleted {
            let id = rows(&a.read_back().unwrap().workspace, "scheduleOverrides")
                .unwrap()
                .find(|row| row["targetKey"] == old_key.as_str())
                .unwrap()["id"]
                .as_str()
                .unwrap()
                .to_owned();
            assert!(a
                .store
                .delete_user_record("schedule_overrides", &id)
                .unwrap());
        } else {
            old_change(
                &a,
                json!({"targetKey": old_key, "targetKind": "course", "room": "Studio 2", "hidden": false}),
            );
        }
        let a = upgraded(&old_version::copy_of(&a));

        assert_day(&day(&a.read_back().unwrap(), &key), Class, room);
        let b = upgraded(&old);
        assert_eq!(
            shown_on(&b.read_back().unwrap(), &key)[0].mark,
            Some(occurrence::SessionMark::Cancelled)
        );
        for view in sync_three(&a, &b) {
            assert_day(&day(&view, &key), Class, room);
        }
    }
}

/// Two devices hold an old cancellation; one lengthens the class to 12:25,
/// converts and marks the lesson `new_mark`; the other converts its copy
/// over the old 10:30 timetable. One old change is one record, whatever
/// timetable converted it, so the newer mark holds everywhere and nothing
/// waits.
#[test]
fn one_old_change_converted_over_two_timetables_is_one_record() {
    for new_mark in [SessionMark::Quiz, SessionMark::Class] {
        let (a, _, _) = device_with_old_change(json!({"mark": "cancelled"}));
        let old = old_version::copy_of(&a);
        let now = a.read_back().unwrap();
        let id = id_where(&now, "title", "Seminar");
        let saved = timetable(&a, Some(&id), &[("08:50", "12:25", "Studio")]);
        let key = lesson_plan::course_classes(&saved.workspace, &saved.school, &id).unwrap()[1]
            .keys[0]
            .clone();
        let a = upgraded(&old_version::copy_of(&a));
        let actual = shown_on(&mutate(&a, mark_intent(&key, new_mark)), &key)[0].mark;
        assert_eq!(actual, Some(new_mark));
        let b = upgraded(&old);
        for view in sync_three(&a, &b) {
            assert_day(&day(&view, &key), new_mark, "Studio");
        }
    }
}

/// Two devices hold an old cancellation of the seminar's first meeting at
/// 08:50. One moves that meeting to 07:00 and adds another at 08:50, then
/// converts and marks the 07:00 lesson a quiz; the other converts its copy
/// over the old meetings, where the first meeting was still at 08:50. The
/// two placed the old change on different lessons: it waits for the person
/// on every device, and once they choose 07:00, every device shows the quiz
/// there and nothing waits.
#[test]
fn a_change_placed_on_different_lessons_waits_for_the_person() {
    let (a, _, _) = device_with_old_change(json!({"mark": "cancelled"}));
    let old = old_version::copy_of(&a);
    let now = a.read_back().unwrap();
    let id = id_where(&now, "title", "Seminar");
    let saved =
        timetable(&a, Some(&id), &[("07:00", "08:40", "Studio"), ("08:50", "10:30", "Studio")]);
    let day = lesson_plan::course_classes(&saved.workspace, &saved.school, &id)
        .unwrap()
        .into_iter()
        .filter(|class| class.date == "2026-04-13")
        .collect::<Vec<_>>();
    let morning = day
        .iter()
        .flat_map(|class| &class.keys)
        .find(|key| key.contains("-weekly-0700-"))
        .unwrap()
        .clone();
    let a = upgraded(&old_version::copy_of(&a));
    mutate(&a, mark_intent(&morning, SessionMark::Quiz));
    let b = upgraded(&old);
    let views = sync_three(&a, &b);
    for view in &views {
        let waiting = reviews(view);
        assert_eq!(waiting.len(), 1);
        assert_eq!(waiting[0].issue, occurrence::SessionIssue::Ambiguous);
    }
    attach_waiting_change(&a, "07:00");
    sync(&a.store, &b.store);
    let c = replica_of(&a);
    for device in [&a, &b, &c] {
        let view = device.read_back().unwrap();
        let shown: Vec<_> = shown_on(&view, &morning)
            .into_iter()
            .map(|v| (v.start_time, v.mark))
            .collect();
        assert_eq!(
            shown,
            vec![
                ("07:00".to_owned(), Some(occurrence::SessionMark::Quiz)),
                ("08:50".to_owned(), Some(occurrence::SessionMark::Class)),
            ]
        );
        assert!(reviews(&view).is_empty());
    }
}

/// A device that has converted a class change imports the backup it came
/// from: the change shows as the backup has it, and stays when the old copy
/// arrives again.
#[test]
fn a_backup_of_the_old_format_restores_changes_this_device_has_converted() {
    let (source, key, _) = device_with_old_change(json!({"mark":"cancelled","room":"Studio 2"}));
    let old = old_version::copy_of(&source);
    let device = upgraded(&old);
    let restore = || {
        app_local::backup::BackupService::new(device.store.clone())
            .restore(&old, store::WorkspaceChangeSource::CloudRestore)
            .unwrap();
        device.read_back().unwrap()
    };
    assert_day(&day(&restore(), &key), Cancelled, "Studio 2");
    let live = |table: &str| -> Vec<Value> {
        let rows = device.store.user_rows(table).unwrap().into_iter();
        rows.filter(|row| row["deletedAt"].is_null()).collect()
    };
    assert_eq!((live("session_records").len(), live("schedule_overrides").len()), (1, 0));
    // An edit made since goes back too.
    mutate(
        &device,
        WorkspaceIntent::MarkSession {
            key: key.clone(),
            mark: "class".into(),
        },
    );
    assert_day(&day(&device.read_back().unwrap(), &key), Class, "Studio 2");
    assert_day(&day(&restore(), &key), Cancelled, "Studio 2");
    let merged = merged_on_a_third_device(&device, &upgraded(&old));
    assert_day(&day(&merged, &key), Cancelled, "Studio 2");
}
