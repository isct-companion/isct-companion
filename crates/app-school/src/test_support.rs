//! What the tests of the crates above take of the readers, which the crate
//! keeps to itself: pages and answers saved from the school, read as a read
//! reads them.

use crate::{
    moodle::validate,
    pages::kyomu::{extract_page, parse_payload, Menu},
};
use app_rules::school::{
    kyomu::{KyomuPayload, STUDENT_TOP},
    lms::{LmsCourseContent, LmsDeadlines, LmsEnrolment},
};
use serde_json::Value;
use std::error::Error;

pub fn validate_enrolment(raw: Value) -> Result<LmsEnrolment, impl Error> {
    validate::validate_enrolment(raw)
}

pub fn validate_course(course_id: u64, state: Value) -> Result<LmsCourseContent, impl Error> {
    validate::validate_course(course_id, state)
}

pub fn validate_deadlines(raw: LmsDeadlines) -> Result<LmsDeadlines, impl Error> {
    validate::validate_deadlines(raw)
}

/// The student page `kind` saved as `html`, at the address the menu of the
/// saved `student_top` links.
pub fn student_page(
    student_top: &str,
    kind: &str,
    html: &str,
) -> Result<KyomuPayload, Box<dyn Error>> {
    let url = Menu::read(STUDENT_TOP, student_top)?.url(kind)?;
    let read = extract_page(&url, html);
    let (_, payload) = parse_payload(&serde_json::to_string(&read)?)?;
    payload.ok_or_else(|| "no payload".into())
}
