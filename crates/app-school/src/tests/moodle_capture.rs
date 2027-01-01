//! Real REST answers shared by the mapping and store tests.
use super::outline::{validate_course, CourseContents};
use app_rules::school::lms::LmsCourseContent;
use serde_json::Value;

pub(crate) fn capture(function: &str) -> Value {
    let path = std::path::Path::new(env!("MOODLE_WS_CAPTURES")).join(format!("{function}.json"));
    let raw = std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    serde_json::from_slice(&raw).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

pub fn course_rows() -> Vec<Value> {
    let timeline = capture("core_course_get_enrolled_courses_by_timeline_classification");
    timeline["courses"].as_array().unwrap().clone()
}

/// The captured course as a read hands it to the store.
pub fn course_content(course_id: u64) -> LmsCourseContent {
    let contents = CourseContents::parse(&capture("core_course_get_contents")).unwrap();
    validate_course(course_id, contents.outline).unwrap()
}
