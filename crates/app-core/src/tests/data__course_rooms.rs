use super::*;
use crate::{
    schedule::{notification_plan, NotificationItem, SchoolReads},
    subscriptions::{
        apply_courses, validate_course_file, CourseManifest, CourseManifestFile, SubscriptionError,
    },
    workspace::{WorkspaceIntent, WorkspaceService},
};

/// Isct-Data's published 2026 course file of undergraduate-4
/// (`tests/fixtures/fetch-isct-data.mjs`).
const PUBLISHED: &str = include_str!("../../tests/fixtures/subscriptions/data/2026/courses.json");
/// 集合と位相第二, 3Q: Monday 5–6 and Thursday 3–4, both in W8E-307.
const PLANNED: &str = "202602375";
/// 集合と位相第一, 1Q.
const PAST: &str = "202602373";

/// The published file with `room` in place of every room of `offering`.
fn with_room(offering: &str, room: &str) -> String {
    let mut file: Value = serde_json::from_str(PUBLISHED).unwrap();
    for row in file["offerings"].as_array_mut().unwrap() {
        if row["id"] == offering {
            for slot in row["schedule"].as_array_mut().unwrap() {
                slot["room"] = room.into();
            }
        }
    }
    file.to_string()
}

struct Planned {
    store: DataStore,
}

impl Planned {
    /// A person in 3Q with one course planned there and one in 1Q, from the
    /// published catalog.
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("isct-course-rooms-{}", Uuid::new_v4()));
        let store = DataStore::initialize_dir(path).unwrap().0;
        let mut profile = store.load_reads().unwrap().0["academicProfile"].clone();
        profile["years"] = json!([{"academicYear":2026,"quarterStarts":{
            "1Q":"2026-01-01","2Q":"2026-01-02","3Q":"2026-01-03","4Q":"2099-12-01"}}]);
        store
            .put_workspace_setting("academicProfile", profile)
            .unwrap();
        let person = Self { store };
        person.publish(PUBLISHED);
        for (offering, term) in [(PLANNED, "2026-3Q"), (PAST, "2026-1Q")] {
            let row = person.store.catalog_offering(offering).unwrap().unwrap();
            WorkspaceService::new(person.store.clone())
                .apply(WorkspaceIntent::AddCatalogCourses {
                    term_id: term.into(),
                    offerings: vec![row],
                })
                .unwrap();
        }
        person
    }

    fn publish(&self, raw: &str) {
        let file = validate_course_file(raw, 2026, "undergraduate-4").unwrap();
        self.store
            .write(None, |transaction| -> Result<(), SubscriptionError> {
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

/// A first read, the same room spelled another way and a past quarter's
/// course tell nothing. One change of a course's room, in both its weekly
/// slots, is one notice; reading the catalog again, merging every course
/// again and switching the language neither repeat nor rename it. A further
/// change is a new one.
#[test]
fn a_room_the_school_changed_is_told_once() {
    let person = Planned::new();
    person.publish(&with_room(PLANNED, "Ｗ８Ｅ－３０７ "));
    person.publish(&with_room(PAST, "W9-325"));
    assert!(person.notices().is_empty());

    person.publish(&with_room(PLANNED, "W9-325"));
    let told = person.notices();
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0].body, "W8E-307 → W9-325");
    assert!(
        told[0].title.contains("Set and Topology II"),
        "{}",
        told[0].title
    );

    person.publish(&with_room(PLANNED, "W9-325"));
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

/// The room a person set for a coming class stays, and the notice says so.
#[test]
fn a_room_the_person_set_stays_when_the_school_changes_it() {
    let person = Planned::new();
    let course = person.store.load_reads().unwrap().0["courses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|course| course["offeringId"] == PLANNED)
        .unwrap()["id"]
        .clone();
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

    person.publish(&with_room(PLANNED, "W9-325"));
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
    let person = Planned::new();
    let register = |room: &str| {
        let row = json!({"id":"registration","offeringId":PLANNED,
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
    let mut file: Value = serde_json::from_str(PUBLISHED).unwrap();
    for row in file["offerings"].as_array_mut().unwrap() {
        if row["id"] == PLANNED {
            for slot in row["schedule"].as_array_mut().unwrap() {
                slot.as_object_mut().unwrap().remove("room");
            }
        }
    }
    let broken = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        person.publish(&file.to_string());
    }));
    assert!(broken.is_err());
    let _ = std::fs::remove_dir_all(person.store.directory());
}
