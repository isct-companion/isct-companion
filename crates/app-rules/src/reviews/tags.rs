//! The one tag table (`config/review-tags.json`) the form, the course page,
//! the review service and its model share.
use serde::Deserialize;
use std::sync::OnceLock;

#[derive(Deserialize)]
pub(super) struct Row {
    pub(super) id: String,
    pub(super) select: Select,
    /// Asked in the form; the others only come from texts and earlier years.
    pub(super) form: bool,
    /// Asked only once one of these is chosen.
    #[serde(default)]
    pub(super) needs: Vec<String>,
    /// Not asked once one of these is chosen.
    #[serde(default)]
    pub(super) unless: Vec<String>,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Select {
    One,
    Many,
    /// The author's own mark, 0 to 100, instead of tags.
    Score,
}

#[derive(Deserialize)]
pub(super) struct Tag {
    pub(super) id: String,
    pub(super) row: String,
    pub(super) kind: String,
    #[serde(default = "yes")]
    pub(super) form: bool,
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

pub(super) fn rows() -> &'static [Row] {
    &table().rows
}

pub(super) fn tag(id: &str) -> Option<&'static Tag> {
    table().tags.iter().find(|tag| tag.id == id)
}

/// Something the class does, not what someone thought of it.
pub(super) fn is_fact(id: &str) -> bool {
    tag(id).is_some_and(|tag| tag.kind == "fact")
}

/// Where a row stands in the table.
pub(super) fn row_order(row: &str) -> usize {
    rows()
        .iter()
        .position(|item| item.id == row)
        .unwrap_or(usize::MAX)
}

/// Where a tag stands in the table: opposite answers keep one order.
pub(super) fn tag_order(id: &str) -> usize {
    table()
        .tags
        .iter()
        .position(|tag| tag.id == id)
        .unwrap_or(usize::MAX)
}

/// The answers the form offers on a row.
pub(super) fn offered(row: &str) -> impl Iterator<Item = &'static Tag> + '_ {
    table()
        .tags
        .iter()
        .filter(move |tag| tag.row == row && tag.form)
}

/// The overall question's answers, which "review my courses" offers inline.
pub fn overall() -> Vec<String> {
    offered("recommend").map(|tag| tag.id.clone()).collect()
}
