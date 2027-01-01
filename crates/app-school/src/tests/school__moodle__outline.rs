use super::*;
use serde_json::json;

/// The outline's readers take a section's number as text too: one dropped
/// here would put every such section's lessons on section 0.
#[test]
fn a_section_number_sent_as_text_is_kept() {
    let state = json!({"section":[{"id":"12","number":"3"},{"id":"13","number":4},{"id":"14"}],
        "cm":[]});
    let outline = CourseOutline::parse_state(&state, MoodleFunction::CourseformatState).unwrap();
    let numbers: Vec<_> = outline
        .sections
        .iter()
        .map(|section| section.number)
        .collect();
    assert_eq!(numbers, [Some(3), Some(4), None]);
}
