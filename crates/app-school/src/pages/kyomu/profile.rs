//! 学籍: the academic identity the profile page shows.
use super::{
    html::{
        by_id, cells, clean_text, first, is, next_element_sibling, select, table_rows, text_content,
    },
    student_pages::{complete, Read},
};
use scraper::Html;
use serde_json::json;
use std::collections::HashMap;

pub(super) fn profile(document: &Html) -> Read {
    let root = by_id(document, "ctl00_ContentPlaceHolder1_divMain")
        .ok_or("The academic profile page shape is unknown.")?;
    let heading = select(root, "h2")
        .into_iter()
        .find(|node| text_content(*node).contains("【現在】"));
    let next = heading.and_then(next_element_sibling);
    let table = next.and_then(|next| {
        if is(next, "table") {
            Some(next)
        } else {
            first(next, "table")
        }
    });
    let (Some(heading), Some(table)) = (heading, table) else {
        return Err("The current academic profile is missing.");
    };
    // Only academic identity leaves the page. Names, student numbers,
    // contacts and other personal rows are deliberately excluded.
    let mut fields = HashMap::new();
    for row in table_rows(table) {
        let row = cells(row);
        fields.insert(
            row.first()
                .map(|cell| clean_text(*cell))
                .unwrap_or_default(),
            row.get(1).map(|cell| clean_text(*cell)).unwrap_or_default(),
        );
    }
    let field = |name: &str| fields.get(name).cloned().unwrap_or_default();
    let admitted = field("入学年月日");
    if field("所属").is_empty()
        || !regex!(r"^[0-9]{4}/[0-9]{2}/[0-9]{2}$")
            .is_some_and(|pattern| pattern.is_match(&admitted))
    {
        return Err("The academic profile fields are incomplete.");
    }
    complete(
        "academic-profile",
        json!({
            "department": field("所属"),
            "admittedOn": admitted.replace('/', "-"),
            "programme": clean_text(heading).replacen("【現在】", "", 1).trim(),
            "entryCategory": field("入学試験区分"),
        }),
        false,
    )
}
