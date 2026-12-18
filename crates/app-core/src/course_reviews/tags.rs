//! The one tag table (`config/review-tags.json`) the form, the course page,
//! the review service and its model share.
use super::model::{FormRow, ReviewDraft};
use super::ReviewError;
use serde::Deserialize;
use std::sync::OnceLock;

#[derive(Deserialize)]
struct Row {
    id: String,
    select: String,
    form: bool,
    more: bool,
    exam: bool,
}

#[derive(Deserialize)]
pub(super) struct Tag {
    pub(super) id: String,
    pub(super) row: String,
    pub(super) kind: String,
}

#[derive(Deserialize)]
struct Table {
    rows: Vec<Row>,
    tags: Vec<Tag>,
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        // Shipped inside the binary; the tag suite fails a table that does
        // not parse.
        serde_json::from_str(include_str!("../../../../config/review-tags.json"))
            .unwrap_or(Table { rows: Vec::new(), tags: Vec::new() })
    })
}

pub(super) fn tag(id: &str) -> Option<&'static Tag> {
    table().tags.iter().find(|tag| tag.id == id)
}

/// A view needs two people to show; a fact one.
pub(super) fn is_view(id: &str) -> bool {
    tag(id).is_some_and(|tag| tag.kind == "view")
}

/// Rows in the table's order.
pub(super) fn row_order(row: &str) -> usize {
    table().rows.iter().position(|item| item.id == row).unwrap_or(usize::MAX)
}

pub(super) fn single(row: &str) -> bool {
    table().rows.iter().any(|item| item.id == row && item.select == "one")
}

pub(super) fn form_rows() -> Vec<FormRow> {
    table()
        .rows
        .iter()
        .filter(|row| row.form)
        .map(|row| FormRow {
            row: row.id.clone(),
            tags: table()
                .tags
                .iter()
                .filter(|tag| tag.row == row.id)
                .map(|tag| tag.id.clone())
                .collect(),
            single: row.select == "one",
            more: row.more,
            exam: row.exam,
        })
        .collect()
}

pub(super) const NO_EXAM: &str = "grade.no-exam";

/// The overall question's answers, which "review my courses" offers inline.
pub(super) fn overall() -> Vec<String> {
    form_rows()
        .into_iter()
        .find(|row| row.row == "recommend")
        .map(|row| row.tags)
        .unwrap_or_default()
}
pub(super) const TEXT_LIMIT: usize = 500;

/// The draft as it may be sent: with no exam, exam questions are dropped;
/// a text is trimmed; one of tags, a score or a text remains.
pub(super) fn settle(mut draft: ReviewDraft) -> Result<ReviewDraft, ReviewError> {
    let exam_rows: Vec<&str> = table().rows.iter().filter(|row| row.exam).map(|row| row.id.as_str()).collect();
    if draft.tags.iter().any(|tag| tag == NO_EXAM) {
        draft
            .tags
            .retain(|id| tag(id).is_none_or(|tag| !exam_rows.contains(&tag.row.as_str())));
    }
    let mut seen_rows = Vec::new();
    for id in &draft.tags {
        let tag = tag(id).ok_or(ReviewError::InvalidInput)?;
        let row = table().rows.iter().find(|row| row.id == tag.row).ok_or(ReviewError::InvalidInput)?;
        if !row.form || (row.select == "one" && seen_rows.contains(&row.id)) {
            return Err(ReviewError::InvalidInput);
        }
        seen_rows.push(row.id.clone());
    }
    draft.tags.dedup();
    draft.text = draft.text.map(|text| text.trim().to_owned()).filter(|text| !text.is_empty());
    if draft.text.as_ref().is_some_and(|text| text.chars().count() > TEXT_LIMIT)
        || draft.score.is_some_and(|score| score > 100)
        || draft.teachers.as_ref().is_some_and(Vec::is_empty)
        || (draft.tags.is_empty() && draft.score.is_none() && draft.text.is_none())
    {
        return Err(ReviewError::InvalidInput);
    }
    Ok(draft)
}

#[cfg(test)]
#[path = "../tests/course_reviews__tags.rs"]
mod tests;
