use super::*;
use crate::course_reviews::model::ReviewDraft;

/// The table ships inside the binary and falls back to empty if it does not
/// parse; every form row must come out with its tags.
#[test]
fn shipped_table_parses_into_form_rows() {
    let rows = form_rows();
    assert!(rows.len() >= 10);
    assert!(rows.iter().all(|row| !row.tags.is_empty()));
    assert!(tag(NO_EXAM).is_some());
}

/// "No exam" drops the exam questions' answers; one answer per single
/// question; something must be said.
#[test]
fn settle_applies_the_form_rules() {
    let exam_tag = form_rows().into_iter().find(|row| row.exam && row.single).unwrap().tags[0].clone();
    let settled = settle(ReviewDraft {
        subject: "0".into(),
        tags: vec![NO_EXAM.into(), exam_tag],
        ..ReviewDraft::default()
    })
    .unwrap();
    assert_eq!(settled.tags, vec![NO_EXAM.to_owned()]);
    let single = form_rows().into_iter().find(|row| row.single && row.tags.len() > 1).unwrap();
    assert!(settle(ReviewDraft { subject: "0".into(), tags: single.tags[..2].to_vec(), ..ReviewDraft::default() }).is_err());
    assert!(settle(ReviewDraft { subject: "0".into(), text: Some("  ".into()), ..ReviewDraft::default() }).is_err());
}
