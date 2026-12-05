//! Real teacher HTML from the locally captured Moodle course outline.
use super::*;

/// Every section summary and activity description of a real course comes
/// out inert, and marking where the course is in a lesson table only adds
/// the row classes, whichever lesson it is at.
#[test]
fn captured_teacher_html_stays_inert_and_schedule_marks_only_add_classes() {
    let path =
        std::path::Path::new(env!("MOODLE_WS_CAPTURES")).join("core_course_get_contents.json");
    let raw = std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let contents: serde_json::Value = serde_json::from_slice(&raw).unwrap();
    let mut bodies = Vec::new();
    for section in contents.as_array().unwrap() {
        bodies.extend(section["summary"].as_str());
        for module in section["modules"].as_array().into_iter().flatten() {
            bodies.extend(module["description"].as_str());
        }
    }
    assert!(
        bodies.iter().any(|body| !body.trim().is_empty()),
        "the captured course has teacher text"
    );
    let marks = Regex::new(r#" class="lmsRow[A-Za-z ]*""#).unwrap();
    for body in bodies {
        let safe = safe_html(body, true);
        let lower = safe.to_lowercase();
        for inert in [
            "<script",
            "<iframe",
            "<form",
            "<style",
            "javascript:",
            " style=",
            " onclick=",
        ] {
            assert!(!lower.contains(inert), "{inert} in {safe}");
        }
        for lesson in 1..=16 {
            assert_eq!(
                marks.replace_all(&mark_schedule(&safe, Some(lesson)), ""),
                safe
            );
        }
    }
}
