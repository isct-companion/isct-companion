//! Real REST answers shared by the mapping and store tests.
use super::{enrolment::course_row, outline::structure_from_contents};
use serde_json::Value;

pub(crate) fn capture(function: &str) -> Value {
    let path = std::path::Path::new(env!("MOODLE_WS_CAPTURES")).join(format!("{function}.json"));
    let raw = std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    serde_json::from_slice(&raw).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

pub fn course_rows() -> Vec<Value> {
    let timeline = capture("core_course_get_enrolled_courses_by_timeline_classification");
    timeline["courses"]
        .as_array()
        .unwrap()
        .iter()
        .map(course_row)
        .collect()
}

pub fn course_state() -> Value {
    let (state, _) = structure_from_contents(&capture("core_course_get_contents")).unwrap();
    state
}
