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
//! `MOODLE_WS_CAPTURES=/path/to/dir cargo test -p app-school --lib moodle::mapping`
use super::*;
#[cfg(moodle_ws_captures)]
use crate::moodle::envelope::has_warnings;
#[cfg(moodle_ws_captures)]
use serde_json::json;

const WS_FILE: &str =
    "https://lms.s.isct.ac.jp/2025/webservice/pluginfile.php/9/mod_resource/content/2/notes.pdf";
const FILE: &str =
    "https://lms.s.isct.ac.jp/2025/pluginfile.php/9/mod_resource/content/2/notes.pdf";

#[test]
fn file_links_are_stored_without_web_service_path_or_credential() {
    assert_eq!(
        plain_file_url(&format!("{WS_FILE}?forcedownload=1&token=abc")).as_deref(),
        Some(format!("{FILE}?forcedownload=1").as_str())
    );
    assert_eq!(
        plain_file_url(&format!("{WS_FILE}?token=abc")).as_deref(),
        Some(FILE)
    );
    // Never another origin, however it looks.
    assert_eq!(
        plain_file_url("https://evil.lms.s.isct.ac.jp/2025/webservice/pluginfile.php/1/x"),
        None
    );
    assert_eq!(
        plain_html(&format!(r#"<img src="{WS_FILE}">"#)),
        format!(r#"<img src="{FILE}">"#)
    );
}

#[test]
fn history_months_cover_the_enrolled_academic_years_up_to_today() {
    let today = NaiveDate::from_ymd_opt(2026, 6, 15).unwrap();
    assert_eq!(
        months_to_read(&[2026, 2025, 2026], today),
        [
            (2026, 4),
            (2026, 5),
            (2026, 6),
            (2025, 4),
            (2025, 5),
            (2025, 6),
            (2025, 7),
            (2025, 8),
            (2025, 9),
            (2025, 10),
            (2025, 11),
            (2025, 12),
            (2026, 1),
            (2026, 2),
            (2026, 3),
        ]
    );
    let years: Vec<i32> = (2000..2010).collect();
    assert_eq!(months_to_read(&years, today).len(), 48);
}

/// One body is cut short and a whole course read stops taking bodies, so
/// later ones keep their cached copy.
#[test]
fn body_budget_bounds_each_body_and_the_whole_course_read() {
    let budget = BodyBudget::new();
    let long = "あ".repeat(150_000);
    assert!(budget.take(&long).unwrap().chars().count() < 150_000);
    assert!((0..100).any(|_| budget.take(&long).is_none()));
}

#[cfg(moodle_ws_captures)]
use crate::moodle::capture::{capture, course_rows};

/// One account's real answers mapped to the shapes the trust boundaries
/// take, as a token read does. The dashboard block feeds the school's grid
/// parser and places only enrolled courses. The course outline names each
/// module once and keeps no web-service file path or credential. A month
/// lists only assignment and quiz deadlines, each keyed by its activity. An
/// assignment status reads as one of the page's states, and announcements
/// retain their IDs and credential-free source links.
#[test]
#[cfg(moodle_ws_captures)]
fn captured_rest_answers_map_to_what_the_trust_boundaries_take() {
    let blocks = capture("core_block_get_dashboard_blocks");
    assert!(!has_warnings(&blocks));
    let grid = dashboard_timetable(&blocks).expect("the dashboard shows the timetable block");
    let courses = course_rows();
    let enrolment = crate::moodle::validate::validate_enrolment(
        json!({"language": "ja", "courses": courses, "timetables": [grid]}),
    )
    .unwrap();
    let enrolled: HashSet<u64> = enrolment.courses.iter().map(|course| course.id).collect();
    let timetable = &enrolment.timetables[0];
    assert!(!timetable.term.is_empty());
    assert!(timetable
        .meetings
        .keys()
        .chain(&timetable.unscheduled)
        .all(|id| enrolled.contains(id)));

    let contents = capture("core_course_get_contents");
    let (state, modules) = structure_from_contents(&contents).unwrap();
    let mut cmids = HashSet::new();
    assert!(modules.iter().all(|(cmid, _)| cmids.insert(*cmid)));
    let stored = state.to_string();
    assert!(!stored.contains("/webservice/pluginfile.php/") && !stored.contains("token="));
    for (_, module) in &modules {
        for file in &module.files {
            assert_eq!(
                plain_file_url(&file.url).as_deref(),
                Some(file.url.as_str())
            );
        }
    }
    crate::moodle::validate::validate_course(1, state).unwrap();

    let deadlines = month_deadlines(&capture("core_calendar_get_calendar_monthly_view"));
    assert!(!deadlines.is_empty(), "the captured month has a deadline");
    assert!(deadlines
        .iter()
        .all(|event| matches!(event["modulename"].as_str(), Some("assign" | "quiz"))));
    // None is dropped at the boundary as a site or personal event.
    let month = crate::moodle::validate::validate_history("2026-01", deadlines.clone()).unwrap();
    assert_eq!(month.events.len(), deadlines.len());

    let assign = assign_state(7, &capture("mod_assign_get_submission_status"))
        .expect("the status names the student's attempt");
    assert!(matches!(
        assign["submission"].as_str(),
        Some("open" | "submitted" | "graded")
    ));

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
        assert_eq!(
            record.id,
            format!("announcement-p{}", id_of(post.get("id")).unwrap())
        );
        assert!(record
            .source_url
            .ends_with(&format!("?d={}", id_of(post.get("discussion")).unwrap())));
    }
}
