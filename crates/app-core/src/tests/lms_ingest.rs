//! The course and enrolment commits are guarded over captured REST answers
//! by the capture path test in `net__moodle__mapping.rs`.
use super::*;
use chrono::TimeZone;

#[test]
fn course_terms_follow_the_grid_and_the_month_in_japan() {
    let now = Utc.with_ymd_and_hms(2026, 10, 20, 3, 0, 0).unwrap();
    let course = |id: u64, year: i32, quarter: u8, shown: &[&str]| StoredLmsCourse {
        id,
        title: String::new(),
        year: Some(year),
        quarter: Some(quarter),
        shown_in: shown.iter().map(|term| term.to_string()).collect(),
    };
    // 3Q now; course 2 started in 2Q but the current grid lists it.
    let courses = [
        course(1, 2026, 3, &[]),
        course(2, 2026, 2, &["2026-3Q"]),
        course(3, 2026, 1, &[]),
        course(4, 2025, 3, &[]),
    ];
    let current = current_lms_term(now);
    assert_eq!(current, (2026, 3));
    let terms: Vec<Term> = courses
        .iter()
        .map(|course| lms_course_term(course, current))
        .collect();
    assert_eq!(
        terms,
        [Term::Current, Term::Current, Term::Past, Term::Frozen]
    );
}

/// Today lists what is new for the student, not every row a read rewrote:
/// old materials stay out after a course's first read, after opening one
/// resolves its link, and after one leaves the outline and comes back.
#[test]
fn only_news_for_the_student_is_stamped_new() {
    use crate::data::{commit_on, migrations};
    use crate::schedule::unseen_recent;
    let mut db = migrations::open_in_memory().unwrap();
    let start = Utc.with_ymd_and_hms(2026, 12, 1, 3, 0, 0).unwrap();
    let day = |n: i64| start + chrono::Duration::days(n);
    let url =
        |kind: &str, id: u64| format!("https://lms.s.isct.ac.jp/2025/mod/{kind}/view.php?id={id}");
    let module = |id: u64, kind: &str| {
        json!({"id":id,"sectionid":7,"module":kind,"name":format!("{kind} {id}"),
            "visible":true,"uservisible":true,"url":url(kind, id)})
    };
    let file = |id: u64, modified: DateTime<Utc>| {
        let mut cm = module(id, "resource");
        cm["modified"] = modified.timestamp().into();
        cm
    };
    let forum = |posted: &[DateTime<Utc>]| {
        let mut cm = module(3, "forum");
        cm["forumPosts"] = posted
            .iter()
            .map(|at| json!({"id":at.timestamp().to_string(),"postedAt":at.to_rfc3339()}))
            .collect();
        cm
    };
    let course = |modules: Vec<Value>| LmsCourseContent {
        course_id: 42,
        sections: vec![json!({"id":7,"title":"Week 1","number":1})],
        modules,
    };
    let enrolment = adpt_isct::lms::validate_enrolment(json!({"language":"ja","courses":[
        {"id":42,"fullname":"講義 / Course","shortname":"2026-42","idnumber":"","coursecategory":"4Q",
         "viewurl":"https://lms.s.isct.ac.jp/2025/course/view.php?id=42","hidden":false}]}))
    .unwrap();
    commit_on(&mut db, |tx| apply_lms_enrolment(tx, &enrolment, start)).unwrap();

    let read = |db: &mut Connection, modules: Vec<Value>, at: DateTime<Utc>| {
        commit_on(db, |tx| apply_lms_course(tx, &course(modules), at)).unwrap();
    };
    let assign = |db: &mut Connection, grades: &[(u64, &str)], at: DateTime<Utc>| {
        let states = serde_json::from_value(json!({"courseId":42,"states":grades
            .iter()
            .map(|(id, grade)| (id.to_string(), json!({"submission":"graded","grade":grade})))
            .collect::<HashMap<_, _>>()}))
        .unwrap();
        commit_on(db, |tx| apply_lms_assign(tx, &states, at)).unwrap();
    };
    let news = |db: &Connection, at: DateTime<Utc>| -> Vec<String> {
        let rows = |table: &str| -> Vec<Value> {
            db.prepare(&format!(
                "SELECT value FROM {table} WHERE missing_since IS NULL"
            ))
            .unwrap()
            .query_map([], |row| row.get::<_, String>(0))
            .unwrap()
            .map(|raw| serde_json::from_str(&raw.unwrap()).unwrap())
            .collect()
        };
        let workspace = json!({"materials":rows("lms_items"),"assignments":rows("assignments")});
        let mut keys: Vec<_> = unseen_recent(&workspace, at.fixed_offset())
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        keys.sort();
        keys
    };

    // The first read: only the file LMS dates within the window is new.
    let mut old = file(1, day(-60));
    let recent = file(2, day(-1));
    let posts = forum(&[day(-30)]);
    let graded = module(4, "assign");
    let outline = |old: &Value| vec![old.clone(), recent.clone(), posts.clone(), graded.clone()];
    read(&mut db, outline(&old), start);
    assign(&mut db, &[(4, "8 / 10")], start);
    assert_eq!(news(&db, start), ["material:lms-item:2"]);

    // A resolved link, a dropped row and its return rewrite rows, no more.
    old["resourceUrl"] = "https://lms.s.isct.ac.jp/2025/pluginfile.php/1/a.pdf".into();
    read(&mut db, outline(&old), day(5));
    read(&mut db, outline(&old).split_off(1), day(6));
    read(&mut db, outline(&old), day(6));
    assert!(news(&db, day(6)).is_empty());

    // An added module, a replaced file, a new post and new grades are news.
    let added = module(5, "quiz");
    let next = vec![
        file(1, day(10)),
        recent.clone(),
        forum(&[day(10), day(-30)]),
        graded.clone(),
        file(6, day(-60)),
        added,
    ];
    read(&mut db, next, day(11));
    assign(&mut db, &[(4, "9 / 10"), (5, "3 / 3")], day(11));
    assert_eq!(
        news(&db, day(11)),
        [
            "grade:lms-assignment:4",
            "grade:lms-assignment:5",
            "material:lms-item:1",
            "material:lms-item:3",
            "material:lms-item:6",
        ]
    );
}
