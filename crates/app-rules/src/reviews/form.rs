//! What a draft is asked next and whether it can be sent. Nothing is
//! required: any one answer, a score or a text is enough.
use super::{
    model::{DraftCheck, FormQuestion, ReviewDraft},
    tags::{self, Row, Select},
};
use crate::error::RuleError;

const TEXT_LIMIT: usize = 500;

fn asked(row: &Row, chosen: &[String]) -> bool {
    row.form
        && (row.needs.is_empty() || row.needs.iter().any(|tag| chosen.contains(tag)))
        && !row.unless.iter().any(|tag| chosen.contains(tag))
}

/// The questions `draft` is asked, in the form's order. An answer to one that
/// is no longer asked goes: a question only needs answers of earlier rows.
fn questions(draft: &mut ReviewDraft) -> Vec<FormQuestion> {
    let mut asked_rows = Vec::new();
    for row in tags::rows() {
        if !asked(row, &draft.tags) {
            draft
                .tags
                .retain(|id| tags::tag(id).is_none_or(|tag| tag.row != row.id));
            continue;
        }
        asked_rows.push(FormQuestion {
            row: row.id.clone(),
            tags: tags::offered(&row.id).map(|tag| tag.id.clone()).collect(),
            single: row.select == Select::One,
            score: row.select == Select::Score,
        });
    }
    asked_rows
}

/// The draft as the form shows it after a change: its questions, without the
/// answers that no longer apply.
pub fn check(mut draft: ReviewDraft) -> DraftCheck {
    let questions = questions(&mut draft);
    let used = draft
        .text
        .as_deref()
        .map_or(0, |text| text.trim().chars().count());
    DraftCheck {
        sendable: settle(draft.clone()).is_ok(),
        text_used: used as u32,
        text_limit: TEXT_LIMIT as u32,
        questions,
        draft,
    }
}

/// The draft as it is sent, or why it cannot be.
pub fn settle(mut draft: ReviewDraft) -> Result<ReviewDraft, RuleError> {
    let refused = |reason: &str| RuleError::InvalidInput(reason.into());
    questions(&mut draft);
    let mut answered = Vec::new();
    for id in &draft.tags {
        let tag = tags::tag(id)
            .filter(|tag| tag.form)
            .ok_or_else(|| refused("The form does not offer this tag."))?;
        let single = tags::rows()
            .iter()
            .any(|row| row.id == tag.row && row.select == Select::One);
        if single && answered.contains(&&tag.row) {
            return Err(refused("The question takes one answer."));
        }
        answered.push(&tag.row);
    }
    draft.tags.sort_by_key(|id| tags::tag_order(id));
    draft.tags.dedup();
    draft.text = draft
        .text
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty());
    if draft
        .text
        .as_ref()
        .is_some_and(|text| text.chars().count() > TEXT_LIMIT)
    {
        return Err(refused("The text is too long."));
    }
    if draft.score.is_some_and(|score| score > 100) {
        return Err(refused("A score is between 0 and 100."));
    }
    draft.teachers = draft.teachers.filter(|names| !names.is_empty());
    if draft.tags.is_empty() && draft.score.is_none() && draft.text.is_none() {
        return Err(refused("Nothing is filled in."));
    }
    Ok(draft)
}

#[cfg(test)]
#[path = "../tests/reviews__form.rs"]
mod tests;
