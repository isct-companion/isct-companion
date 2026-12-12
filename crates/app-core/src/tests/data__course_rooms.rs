use super::*;
#[cfg(rooms_export)]
use crate::schedule::{notification_plan, NotificationItem, SchoolReads};
use crate::{
    subscriptions::{
        apply_courses, validate_course_file, CourseManifest, CourseManifestFile, SubscriptionError,
    },
    workspace::{WorkspaceIntent, WorkspaceService},
    workspace_changes::{changes_for, WorkspaceChange},
};

/// Isct-Data's published 2026 course file of undergraduate-4
/// (`tests/fixtures/fetch-isct-data.mjs`).
const PUBLISHED: &str = include_str!("../../tests/fixtures/subscriptions/data/2026/courses.json");
/// 集合と位相第二, 3Q: Monday 5–6 and Thursday 3–4, both in W8E-307.
const TAKEN: &str = "202602375";
/// 集合と位相第一, 1Q.
const PAST: &str = "202602373";
/// プログラミング第一, 3Q, only in the plan.
const PLANNED: &str = "202602384";
/// 代数系, 4Q, neither taken nor planned.
const OTHER: &str = "202602377";

/// The published file with the schedule of `offering` edited.
fn with_schedule(offering: &str, edit: impl Fn(&mut Vec<Value>)) -> String {
    let mut file: Value = serde_json::from_str(PUBLISHED).unwrap();
    for row in file["offerings"].as_array_mut().unwrap() {
        if row["id"] == offering {
            edit(row["schedule"].as_array_mut().unwrap());
        }
    }
    file.to_string()
}

/// The published file with `room` in place of every room of `offering`.
fn with_room(offering: &str, room: &str) -> String {
    with_schedule(offering, |slots| {
        for slot in slots {
            slot["room"] = room.into();
        }
    })
}

#[derive(Default)]
struct Heard(std::sync::Mutex<BTreeSet<WorkspaceChange>>);

impl CommitObserver for Heard {
    fn committed(&self, _: WorkspaceChangeSource, _: u64, tables: &BTreeSet<String>) {
        self.0.lock().unwrap().extend(changes_for(tables));
    }
}

#[cfg(rooms_export)]
const ROOMS: &str = include_str!(env!("ISCT_ROOMS_EXPORT"));

struct Person {
    store: DataStore,
    heard: Arc<Heard>,
}

impl Person {
    /// A person in 3Q who takes one course there and took one in 1Q, as the
    /// LMS lists them, and plans another for 3Q, from the published catalog.
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("isct-course-rooms-{}", Uuid::new_v4()));
        let store = DataStore::initialize_dir(path).unwrap().0;
        let mut profile = store.load_reads().unwrap().0["academicProfile"].clone();
        profile["years"] = json!([{"academicYear":2026,"quarterStarts":{
            "1Q":"2026-01-01","2Q":"2026-01-02","3Q":"2026-01-03","4Q":"2099-12-01"}}]);
        store
            .put_workspace_setting("academicProfile", profile)
            .unwrap();
        let heard = Arc::new(Heard::default());
        store.observe(heard.clone());
        let person = Self { store, heard };
        person.publish(PUBLISHED);
        let enrolment: adpt_isct::lms::LmsEnrolment = serde_json::from_value(json!({
            "language":"ja",
            "courses":[
                {"id":98,"idnumber":PAST,"shortname":"MCS.T201[2026]","fullname":"集合と位相第一","coursecategory":3},
                {"id":99,"idnumber":TAKEN,"shortname":"MCS.T221[2026]","fullname":"集合と位相第二","coursecategory":3}],
            "timetables":[
                {"term":"2026-1Q","meetings":{"98":[{"day":1,"periods":[3,4]},{"day":4,"periods":[3,4]}]},"unscheduled":[]},
                {"term":"2026-3Q","meetings":{"99":[{"day":1,"periods":[5,6]},{"day":4,"periods":[3,4]}]},"unscheduled":[]}]
        }))
        .unwrap();
        person
            .store
            .write(Some(WorkspaceChangeSource::SchoolPull), |transaction| {
                crate::lms_ingest::apply_lms_enrolment(transaction, &enrolment, crate::clock::now())
                    .map_err(|error| DataError::from(error.to_string()))
            })
            .unwrap();
        let planned = person.store.catalog_offering(PLANNED).unwrap().unwrap();
        WorkspaceService::new(person.store.clone())
            .apply(WorkspaceIntent::AddCatalogCourses {
                term_id: "2026-3Q".into(),
                offerings: vec![planned],
            })
            .unwrap();
        person
    }

    /// The same person on a device that has read the published room table;
    /// without one no change is told.
    #[cfg(rooms_export)]
    fn with_rooms() -> Self {
        let person = Self::new();
        person.put_rooms();
        person
    }

    #[cfg(rooms_export)]
    fn put_rooms(&self) {
        self.store
            .write(Some(WorkspaceChangeSource::SchoolPull), |transaction| {
                put_room_table(transaction, ROOMS, 0)
            })
            .unwrap();
    }

    fn course(&self) -> Value {
        let (workspace, _) = self.store.load_reads().unwrap();
        array(&workspace, "courses")
            .iter()
            .find(|course| course["offeringId"] == TAKEN)
            .unwrap()
            .clone()
    }

    fn publish(&self, raw: &str) {
        let file = validate_course_file(raw, 2026, "undergraduate-4").unwrap();
        self.store
            .catalog_write(2026, |transaction| -> Result<(), SubscriptionError> {
                apply_courses(
                    transaction,
                    &CourseManifest {
                        academic_year: 2026,
                        files: vec![CourseManifestFile {
                            source: "courses/2026/undergraduate-4.json".into(),
                            hash: raw.len().to_string(),
                            file: Some(file),
                            stored_rows: 0,
                        }],
                    },
                )?;
                Ok(())
            })
            .unwrap();
    }

    #[cfg(rooms_export)]
    fn notices(&self) -> Vec<NotificationItem> {
        let (workspace, school): (Arc<Value>, Arc<SchoolReads>) = self.store.load_reads().unwrap();
        let now = crate::clock::now().fixed_offset();
        notification_plan(
            &workspace,
            &school,
            now,
            now + chrono::Duration::days(1),
            None,
        )
        .unwrap()
        .items
        .into_iter()
        .filter(|item| item.key.starts_with("room:"))
        .collect()
    }
}

/// A first read, the same room spelled another way, a past quarter's course
/// and one that is only planned tell nothing. One change of a course's room,
/// in both its weekly slots, is one notice; reading the catalog again, merging every course
/// again and switching the language neither repeat nor rename it. A further
/// change is a new one.
#[cfg(rooms_export)]
#[test]
fn a_room_the_school_changed_is_told_once() {
    let person = Person::with_rooms();
    person.publish(&with_room(TAKEN, "Ｗ８Ｅ－３０７ "));
    person.publish(&with_room(PAST, "W9-325"));
    person.publish(&with_room(PLANNED, "W9-325"));
    assert!(person.notices().is_empty());

    person.publish(&with_room(TAKEN, "W9-325"));
    let told = person.notices();
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0].body, "W8E-307 → W9-325");
    assert!(
        told[0].title.contains("Set and Topology II"),
        "{}",
        told[0].title
    );

    person.publish(&with_room(TAKEN, "W9-325"));
    person
        .store
        .write(None, |transaction| {
            transaction.execute("DELETE FROM merge_state", [])?;
            transaction.execute("DELETE FROM merged_rows", [])?;
            Ok::<_, DataError>(())
        })
        .unwrap();
    person
        .store
        .put_workspace_setting("devicePreferences", json!({"contentLanguage":"ja"}))
        .unwrap();
    let again = person.notices();
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].key, told[0].key);
    assert!(again[0].title.contains("集合と位相第二"));

    person.publish(PUBLISHED);
    let back = person.notices();
    assert_eq!(back.len(), 1);
    assert_ne!(back[0].key, told[0].key);
    let _ = std::fs::remove_dir_all(person.store.directory());
}

/// The syllabus may list one slot once for each of its rooms (PHY.P610 in
/// 2026). The class shows them all, in its order; listing them in another
/// order is no change, and another room in place of either is.
#[test]
fn a_slot_listed_once_for_each_room_keeps_them_all() {
    #[cfg(not(rooms_export))]
    let person = Person::new();
    #[cfg(rooms_export)]
    let person = Person::with_rooms();
    let monday_in = |rooms: [&str; 2]| {
        with_schedule(TAKEN, |slots| {
            let monday = slots.iter().position(|slot| slot["day"] == 1).unwrap();
            let slot = slots.remove(monday);
            for room in rooms {
                slots.push(slot.clone());
                slots.last_mut().unwrap()["room"] = room.into();
            }
        })
    };
    person.publish(&monday_in(["M-143B", "M-102"]));
    let course = person.course();
    let rooms: Vec<_> = array(&course, "meetings")
        .iter()
        .map(|meeting| (meeting["days"][0].clone(), text(meeting, "room")))
        .collect();
    assert_eq!(rooms, [(json!(1), "M-143B, M-102"), (json!(4), "W8E-307")]);
    #[cfg(rooms_export)]
    {
        let told = person.notices();
        assert_eq!(told[0].body, "W8E-307 → M-143B, M-102");

        person.publish(&monday_in(["M-102", "M-143B"]));
        assert_eq!(person.notices()[0].key, told[0].key);
        person.publish(&monday_in(["M-102", "M-101"]));
        assert_eq!(person.notices()[0].body, "M-102, M-143B → M-102, M-101");
    }
    let _ = std::fs::remove_dir_all(person.store.directory());
}

/// A course without a weekly slot shows its room and is told of too, and a
/// notice not yet delivered goes with the course when the person withdraws
/// from it or takes it off the timetable.
#[cfg(rooms_export)]
#[test]
fn an_intensive_course_is_told_until_it_leaves_the_timetable() {
    let person = Person::with_rooms();
    let held_in = |room: &str| {
        with_schedule(TAKEN, |slots| {
            *slots = vec![json!({"kind":"intensive","room":room})];
        })
    };
    person.publish(&held_in("田町511(大学院製図室)"));
    assert!(person.notices().is_empty(), "no slot in common");
    person.publish(&held_in("W9-325"));
    assert_eq!(person.notices()[0].body, "CIC-511 → W9-325");

    let course = person.course();
    let (workspace, school) = person.store.load_reads().unwrap();
    let mut withdrawn = workspace.as_ref().clone();
    for row in withdrawn["memberships"].as_array_mut().unwrap() {
        row["status"] = "withdrawn".into();
    }
    assert!(taken_courses(&withdrawn).unwrap().is_empty());
    let detail = crate::schedule::course_detail(&workspace, &school, text(&course, "id"));
    let rooms: Vec<_> = detail.rooms.iter().map(|room| &room.label).collect();
    assert_eq!(rooms, ["W9-325"]);
    WorkspaceService::new(person.store.clone())
        .apply(WorkspaceIntent::SetCourseOnTimetable {
            course_id: text(&course, "id").into(),
            on_timetable: false,
        })
        .unwrap();
    assert!(person.notices().is_empty());
    let _ = std::fs::remove_dir_all(person.store.directory());
}

/// The whole way from the published table to the notice: a change found
/// without a table waits for one, which plans reminders, widgets and the
/// finder again; another spelling of the same room is none, and a change is
/// told in codes.
#[cfg(rooms_export)]
#[test]
fn the_room_table_decides_what_is_another_room() {
    let person = Person::new();
    person.publish(&with_room(TAKEN, "M-374"));
    assert!(person.notices().is_empty());
    person.heard.0.lock().unwrap().clear();
    person.put_rooms();
    let heard = person.heard.0.lock().unwrap().clone();
    assert!(
        [WorkspaceChange::Courses, WorkspaceChange::Exams]
            .iter()
            .all(|change| heard.contains(change)),
        "{heard:?}"
    );
    let told = person.notices();
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].body, "W8E-307 → M-374");
    person.publish(&with_room(TAKEN, "M-374 (H131)"));
    assert_eq!(person.notices()[0].key, told[0].key);
    person.publish(&with_room(TAKEN, "Ｗ９－３２４"));
    assert_eq!(person.notices()[0].body, "M-374 → W9-324");
    let _ = std::fs::remove_dir_all(person.store.directory());
}

/// A catalog commit that changes one of the person's courses is heard as a
/// course change, which plans reminders and widgets again; one that changes
/// only other offerings is not.
#[test]
fn a_catalog_commit_that_changes_a_taken_course_is_heard() {
    let person = Person::new();
    let hears = |raw: &str| {
        person.heard.0.lock().unwrap().clear();
        person.publish(raw);
        person.heard.0.lock().unwrap().clone()
    };
    assert!(hears(&with_room(OTHER, "W9-325")).is_empty());
    assert_eq!(
        hears(&with_room(TAKEN, "W9-325")),
        BTreeSet::from([WorkspaceChange::Courses])
    );
    let _ = std::fs::remove_dir_all(person.store.directory());
}

/// The room a person set for a coming class stays, and the notice says so.
#[cfg(rooms_export)]
#[test]
fn a_room_the_person_set_stays_when_the_school_changes_it() {
    let person = Person::with_rooms();
    let course = person.course()["id"].clone();
    person
        .store
        .put_user_record(
            "schedule_overrides",
            json!({"id":"mine","targetKey":format!("{}-weekly-0-2099-10-05", course.as_str().unwrap()),
                "targetKind":"course","courseId":course,"date":"2099-10-05","room":"M-123",
                "hidden":false}),
        )
        .unwrap();
    assert!(person.notices().is_empty(), "the person's own edit");

    person.publish(&with_room(TAKEN, "W9-325"));
    let told = person.notices();
    assert_eq!(told.len(), 1);
    assert_ne!(told[0].body, "W8E-307 → W9-325");
    assert!(
        told[0].body.contains("W8E-307 → W9-325"),
        "{}",
        told[0].body
    );
    let (workspace, _) = person.store.load_reads().unwrap();
    assert_eq!(workspace["scheduleOverrides"][0]["room"], "M-123");
    let _ = std::fs::remove_dir_all(person.store.directory());
}

/// The check development builds run stops a registration whose room the
/// syllabus lacks, and accepts one that names another room.
#[test]
fn a_room_only_kyomu_names_breaks_the_premise() {
    let person = Person::new();
    let register = |room: &str| {
        let row = json!({"id":"registration","offeringId":TAKEN,
            "schedule":[{"day":"月","periods":[5,6],"quarter":"3Q","room":room}]});
        person.store.write(None, |transaction| {
            transaction.execute(
                "INSERT OR REPLACE INTO registrations(id,value,hash,updated_at,updated_by,rev)
                 VALUES('registration',?1,?1,'','kyomu',1)",
                [row.to_string()],
            )?;
            Ok::<_, DataError>(())
        })
    };
    register("W9-325").unwrap();
    let without_rooms = with_schedule(TAKEN, |slots| {
        for slot in slots {
            slot.as_object_mut().unwrap().remove("room");
        }
    });
    let broken = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        person.publish(&without_rooms);
    }));
    assert!(broken.is_err());
    let _ = std::fs::remove_dir_all(person.store.directory());
}
