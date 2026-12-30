//! Moodle's answers carry an account's courses and grades, so none is
//! committed. The capture tests read REST answers saved from one account into
//! the directory in `MOODLE_WS_CAPTURES`, kept outside the repository. Take
//! the "Moodle mobile web service" key from the LMS's Preferences → Security
//! keys (never paste it anywhere else), and save each answer of
//! `curl -s https://lms.s.isct.ac.jp/2025/webservice/rest/server.php
//! -d moodlewsrestformat=json -d wstoken=<key> -d wsfunction=<function> <args>`
//! as `<function>.json`:
//!
//! - `core_block_get_dashboard_blocks`: `-d returncontents=1`;
//! - `core_course_get_enrolled_courses_by_timeline_classification`:
//!   `-d classification=all -d limit=0 -d offset=0 -d sort=fullname`;
//! - `core_course_get_contents`: `-d courseid=<an enrolled course with files>`;
//! - `core_calendar_get_calendar_monthly_view`: `-d year=<y> -d month=<m>
//!   -d courseid=1 -d categoryid=0 -d day=1`, a month with an assignment due;
//! - `mod_assign_get_submission_status`: `-d assignid=<an assignment's id>`;
//! - `mod_forum_get_forum_discussions`: `-d forumid=<a course's news forum>
//!   -d sortorder=-1 -d page=0 -d perpage=5`.
//!
//! `MOODLE_COURSE_ID` is the `courseid` the course contents were saved for.
//! The tests are compiled only when `MOODLE_WS_CAPTURES` names a directory
//! (`moodle_ws_captures`, `build.rs`), the commit test in app-core also only when
//! `MOODLE_COURSE_ID` is set (`moodle_course_id`); an answer missing from the
//! directory fails its test.
//!
//! `MOODLE_WS_CAPTURES=/path/to/dir cargo test -p app-school --lib moodle::captured`
use super::{
    calendar::history_of_month,
    coursework::assignment_state,
    forum::forum_post,
    links::plain_file_url,
    outline::{validate_course, CourseContents},
    timetable::dashboard_timetable,
};
use crate::moodle::envelope::has_warnings;
use app_rules::school::lms::id_of;
use std::collections::HashSet;

use crate::moodle::capture::{capture, course_rows};

/// One account's real answers mapped to the shapes the trust boundaries
/// take, as a token read does. The dashboard block feeds the school's grid
/// parser and places only enrolled courses. The course outline names each
/// module once and keeps no web-service file path or credential. A month
/// lists only assignment and quiz deadlines, each keyed by its activity. An
/// assignment status reads as one of the page's states, and announcements
/// retain their IDs and credential-free source links.
#[test]
fn captured_rest_answers_map_to_what_the_trust_boundaries_take() {
    let blocks = capture("core_block_get_dashboard_blocks");
    assert!(!has_warnings(&blocks));
    let grid = dashboard_timetable(&blocks).expect("the dashboard shows the timetable block");
    let courses = course_rows();
    let enrolment =
        crate::moodle::enrolment::validate_enrolment("ja".into(), courses, vec![grid]).unwrap();
    let enrolled: HashSet<u64> = enrolment.courses.iter().map(|course| course.id).collect();
    let timetable = &enrolment.timetables[0];
    assert!(!timetable.term.is_empty());
    assert!(timetable
        .meetings
        .keys()
        .chain(&timetable.unscheduled)
        .all(|id| enrolled.contains(id)));

    let contents = capture("core_course_get_contents");
    let CourseContents { outline, files } = CourseContents::parse(&contents).unwrap();
    let mut cmids = HashSet::new();
    assert!(outline
        .modules
        .iter()
        .all(|module| cmids.insert(module.id.unwrap())));
    for file in files.values().flatten() {
        assert_eq!(plain_file_url(&file.url).as_deref(), Some(file.url.as_str()));
    }
    let stored = serde_json::to_string(&validate_course(1, outline).unwrap()).unwrap();
    assert!(!stored.contains("/webservice/pluginfile.php/") && !stored.contains("token="));

    let view = capture("core_calendar_get_calendar_monthly_view");
    let month = history_of_month("2026-01".into(), &view).unwrap();
    assert!(!month.events.is_empty(), "the captured month has a deadline");
    assert!(month
        .events
        .iter()
        .all(|event| matches!(event["modulename"].as_str(), Some("assign" | "quiz"))));
    // None is dropped at the boundary as a site or personal event.
    let listed = view["weeks"].as_array().unwrap().iter();
    let listed = listed
        .flat_map(|week| week["days"].as_array().unwrap())
        .flat_map(|day| day["events"].as_array().unwrap())
        .filter(|event| matches!(event["modulename"].as_str(), Some("assign" | "quiz")))
        .filter(|event| matches!(event["eventtype"].as_str(), Some("due" | "close")));
    assert_eq!(month.events.len(), listed.count());

    let assign = assignment_state(&capture("mod_assign_get_submission_status"), None)
        .expect("the status names the student's attempt");
    assert!(matches!(assign.submission.as_str(), "open" | "submitted" | "graded"));

    let discussions = capture("mod_forum_get_forum_discussions");
    assert!(!has_warnings(&discussions));
    let posts = discussions["discussions"].as_array().unwrap();
    assert!(!posts.is_empty(), "the captured forum has an announcement");
    for post in posts {
        let record = forum_post(post).unwrap();
        assert!(
            !record.body_html.contains("/webservice/pluginfile.php/")
                && !record.body_html.contains("token=")
        );
        assert_eq!(record.id, format!("announcement-p{}", id_of(post.get("id")).unwrap()));
        assert!(record
            .source_url
            .ends_with(&format!("?d={}", id_of(post.get("discussion")).unwrap())));
    }
}
