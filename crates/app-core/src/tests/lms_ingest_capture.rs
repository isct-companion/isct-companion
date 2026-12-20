//! The captured Moodle answers (app-school's mapping tests) through to the store.
use app_local::store::migrations;
use app_rules::school::lms::{id_of, LmsCourseContent};
use app_school::moodle::capture::{course_rows, course_state};
use app_school::test_support::{validate_course, validate_enrolment};
use serde_json::{json, Value};

fn missing(connection: &rusqlite::Connection, table: &str, id: &str) -> bool {
    connection
        .query_row(
            &format!("SELECT missing_since IS NOT NULL FROM {table} WHERE id=?1"),
            [id],
            |row| row.get(0),
        )
        .unwrap()
}

/// The items LMS ingest stamped as shown to the student for the first time.
fn stamped_new(connection: &rusqlite::Connection) -> Vec<String> {
    let mut statement = connection
        .prepare(
            "SELECT id FROM lms_items WHERE json_extract(value, '$.newAt') IS NOT NULL ORDER BY id",
        )
        .unwrap();
    statement
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// One captured course from its REST answers to stored rows, as a token read
/// commits it: every module of the outline is stored; the same outline read
/// again writes nothing but the key's freshness, so no view hears of a change
/// and cloud sync captures nothing; a module the outline no longer lists, and
/// a course the enrolment no longer lists, are marked missing; and a course
/// outside the enrolment is not written.
#[test]
fn a_captured_course_commits_once_and_marks_what_its_outline_dropped() {
    use app_local::{
        ingest::lms::{apply_lms_course, apply_lms_enrolment, stored_modules, IngestError},
        store::{
            commit_on,
            workspace_changes::{changes_for, touches_user_data},
        },
    };
    use app_rules::workspace::changes::WorkspaceChange;
    let course_id: u64 = env!("MOODLE_COURSE_ID")
        .parse()
        .expect("MOODLE_COURSE_ID is a course id");
    let courses = course_rows();
    let enrolment = |courses: Vec<Value>| {
        validate_enrolment(json!({"language": "ja", "courses": courses})).unwrap()
    };
    let state = course_state();
    let content = validate_course(course_id, state).unwrap();
    assert!(
        content.modules.len() >= 2,
        "the captured course lists modules"
    );

    let mut connection = migrations::open_in_memory().unwrap();
    let now = app_infra::clock::now();
    commit_on(&mut connection, |tx| {
        apply_lms_enrolment(tx, &enrolment(courses.clone()), now)
    })
    .unwrap();
    commit_on(&mut connection, |tx| apply_lms_course(tx, &content, now)).unwrap();
    assert_eq!(
        stored_modules(&connection, course_id).unwrap().len(),
        content.modules.len()
    );

    let (_, tables) = commit_on(&mut connection, |tx| apply_lms_course(tx, &content, now)).unwrap();
    assert_eq!(changes_for(&tables), [WorkspaceChange::Freshness].into());
    assert!(!touches_user_data(&tables));

    let mut dropped = content.clone();
    let gone = dropped.modules.pop().unwrap();
    let gone = format!("lms-item:{}", id_of(gone.get("id")).unwrap());
    let kept = format!("lms-item:{}", id_of(dropped.modules[0].get("id")).unwrap());
    commit_on(&mut connection, |tx| apply_lms_course(tx, &dropped, now)).unwrap();
    assert!(missing(&connection, "lms_items", &gone));
    assert!(!missing(&connection, "lms_items", &kept));
    commit_on(&mut connection, |tx| apply_lms_course(tx, &content, now)).unwrap();
    assert!(!missing(&connection, "lms_items", &gone));
    assert!(stamped_new(&connection).is_empty());

    let shown = |cm: &Value| {
        cm.get("visible").and_then(Value::as_bool) == Some(true)
            && cm.get("uservisible").and_then(Value::as_bool) == Some(true)
    };
    let mut withheld = content.clone();
    let first = withheld
        .modules
        .iter()
        .position(shown)
        .expect("the captured course shows a module");
    let first = withheld.modules.remove(first);
    let mut later = migrations::open_in_memory().unwrap();
    commit_on(&mut later, |tx| {
        apply_lms_enrolment(tx, &enrolment(courses.clone()), now)
    })
    .unwrap();
    commit_on(&mut later, |tx| apply_lms_course(tx, &withheld, now)).unwrap();
    commit_on(&mut later, |tx| apply_lms_course(tx, &content, now)).unwrap();
    assert_eq!(
        stamped_new(&later),
        [format!("lms-item:{}", id_of(first.get("id")).unwrap())]
    );

    let other = LmsCourseContent {
        course_id: courses
            .iter()
            .filter_map(|course| id_of(course.get("id")))
            .max()
            .unwrap()
            + 1,
        ..content.clone()
    };
    assert!(matches!(
        commit_on(&mut connection, |tx| apply_lms_course(tx, &other, now)),
        Err(IngestError::NotEnrolled(_))
    ));

    let without: Vec<Value> = courses
        .into_iter()
        .filter(|course| id_of(course.get("id")) != Some(course_id))
        .collect();
    commit_on(&mut connection, |tx| {
        apply_lms_enrolment(tx, &enrolment(without), now)
    })
    .unwrap();
    assert!(missing(
        &connection,
        "lms_courses",
        &format!("lms-course:{course_id}")
    ));
}
