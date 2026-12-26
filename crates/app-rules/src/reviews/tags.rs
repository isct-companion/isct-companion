//! The one tag table (`config/review-tags.json`) the form, the course page,
//! the review service and its model share.
use super::{layout, BrowseTag, Leaders};
use serde::Deserialize;
use std::sync::OnceLock;

#[derive(Deserialize)]
pub(crate) struct Row {
    pub(crate) id: String,
    pub(crate) select: Select,
    /// Asked in the form; the others only come from texts and earlier years.
    pub(crate) form: bool,
    /// Asked only once one of these is chosen.
    #[serde(default)]
    pub(crate) needs: Vec<String>,
    /// Not asked once one of these is chosen.
    #[serde(default)]
    pub(crate) unless: Vec<String>,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Select {
    One,
    Many,
    /// The author's own mark, 0 to 100, instead of tags.
    Score,
}

#[derive(Deserialize)]
pub(crate) struct Tag {
    pub(crate) id: String,
    pub(crate) row: String,
    pub(crate) kind: String,
    #[serde(default = "yes")]
    pub(crate) form: bool,
}

fn yes() -> bool {
    true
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
        serde_json::from_str(include_str!("../../../../config/review-tags.json")).unwrap_or(Table {
            rows: Vec::new(),
            tags: Vec::new(),
        })
    })
}

pub(crate) fn rows() -> &'static [Row] {
    &table().rows
}

pub(crate) fn tag(id: &str) -> Option<&'static Tag> {
    table().tags.iter().find(|tag| tag.id == id)
}

/// Something the class does, not what someone thought of it.
pub(crate) fn is_fact(id: &str) -> bool {
    tag(id).is_some_and(|tag| tag.kind == "fact")
}

/// Where a row stands in the table.
pub(crate) fn row_order(row: &str) -> usize {
    rows()
        .iter()
        .position(|item| item.id == row)
        .unwrap_or(usize::MAX)
}

/// Where a tag stands in the table: opposite answers keep one order.
pub(crate) fn tag_order(id: &str) -> usize {
    table()
        .tags
        .iter()
        .position(|tag| tag.id == id)
        .unwrap_or(usize::MAX)
}

/// The answers of a row, which the form offers or others gave.
pub(crate) fn of_row(row: &str) -> impl Iterator<Item = &'static Tag> + '_ {
    table().tags.iter().filter(move |tag| tag.row == row)
}

/// The answers the form offers on a row, opposite ones as the page's bars
/// have them.
pub(crate) fn offered(row: &str) -> Vec<String> {
    let mut offered: Vec<_> = of_row(row).filter(|tag| tag.form).collect();
    offered.sort_by_key(|tag| layout::side(&tag.id));
    offered.into_iter().map(|tag| tag.id.clone()).collect()
}

/// The question and the answer a filter asks for.
fn wanted(tag: BrowseTag) -> (&'static str, &'static str) {
    match tag {
        BrowseTag::NoExam => ("exam", "grade.no-exam"),
        BrowseTag::NoAttendance => ("attendance", "class.att-none"),
        BrowseTag::LightWork => ("workload", "work.light"),
        BrowseTag::OpenBook => ("materials", "exam.open"),
        BrowseTag::LikePastPapers => ("pastPapers", "exam.past-like"),
    }
}

impl Leaders {
    /// Whether `tag` is the answer most people gave on its question.
    pub(crate) fn say(&self, tag: BrowseTag) -> bool {
        let (row, answer) = wanted(tag);
        self.answers.get(row).is_some_and(|given| given == answer)
    }
}

/// The overall question's answers, which "review my courses" offers inline.
pub fn overall() -> Vec<String> {
    offered("recommend")
}
