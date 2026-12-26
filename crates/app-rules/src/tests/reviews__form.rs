use super::*;
use crate::reviews::{
    layout,
    model::{TagCount, TagRow},
};

fn draft(tags: &[&str]) -> ReviewDraft {
    ReviewDraft {
        subject: "00000000".into(),
        tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
        ..ReviewDraft::default()
    }
}

/// The table ships inside the binary and falls back to empty if it does not
/// parse; every question with answers must offer some, and what a question
/// waits for must be answerable before it.
#[test]
fn shipped_table_makes_a_form() {
    let asked: Vec<_> = tags::rows().iter().filter(|row| row.form).collect();
    assert!(!asked.is_empty());
    for row in &asked {
        assert!(
            row.select == Select::Score || tags::offered(&row.id).next().is_some(),
            "{}",
            row.id
        );
        for id in row.needs.iter().chain(&row.unless) {
            let answer = tags::tag(id).filter(|tag| tag.form).expect(id);
            assert!(tags::row_order(&answer.row) < tags::row_order(&row.id), "{id}");
        }
    }
}

/// Without an exam the exam's questions go, answers included, down to what
/// may be brought into it; whoever named attendance is not asked about it.
#[test]
fn answers_go_with_their_question() {
    let open = [
        "basis.final-exam",
        "basis.attendance",
        "exam.open",
        "bring.sheet",
    ];
    let with = check(draft(&open));
    let rows = |check: &DraftCheck| -> Vec<String> {
        check
            .questions
            .iter()
            .map(|question| question.row.clone())
            .collect()
    };
    assert_eq!(with.draft.tags, open);
    assert!(rows(&with).contains(&"bring".into()));
    assert!(!rows(&with).contains(&"attendance".into()));

    let without = check(draft(&open[1..]));
    assert_eq!(without.draft.tags, ["basis.attendance"]);
    assert!(!rows(&without)
        .iter()
        .any(|row| ["exam", "materials", "bring"].contains(&row.as_str())));
}

/// Any one answer is enough, but there must be one, and a question that takes
/// one answer takes no second.
#[test]
fn only_what_can_be_sent_settles() {
    assert!(settle(draft(&["all.recommend"])).is_ok());
    assert!(settle(ReviewDraft { score: Some(88), ..draft(&[]) }).is_ok());
    let text = |text: &str| ReviewDraft {
        text: Some(text.into()),
        ..draft(&[])
    };
    assert_eq!(settle(text(" よかった ")).unwrap().text.as_deref(), Some("よかった"));
    assert!(settle(text("  ")).is_err());
    assert!(settle(draft(&["all.recommend", "all.not-rec"])).is_err());
    // Answered only by earlier years, never by the form.
    assert!(settle(draft(&["grade.exam-only"])).is_err());
}

/// The subject page drops an answer that is on no bar and in no group.
#[test]
fn every_answer_has_a_place_on_the_page() {
    // Said under another answer, as a length or what may be brought.
    let details = ["reportLength", "bring"];
    let rows = || {
        tags::rows()
            .iter()
            .filter(|row| !details.contains(&row.id.as_str()))
    };
    for row in rows() {
        for tag in tags::of_row(&row.id) {
            let said = TagRow {
                row: row.id.clone(),
                tags: vec![TagCount {
                    tag: tag.id.clone(),
                    count: 1,
                    share: 1.,
                    details: Vec::new(),
                }],
            };
            let bars = layout::opposed(std::slice::from_ref(&said), 1);
            let groups = layout::groups(vec![said]);
            assert_eq!(bars.len() + groups.len(), 1, "{}", tag.id);
        }
    }
}
