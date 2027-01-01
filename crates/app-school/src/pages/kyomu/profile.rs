//! 学籍: the academic identity the profile page shows.
use super::{
    html::{
        by_id, cells, clean_text, first, is, next_element_sibling, select, table_rows, text_content,
    },
    student_pages::Incomplete,
};
use crate::pages::SchoolParseError;
use chrono::NaiveDate;
use scraper::{ElementRef, Html};
use serde::Serialize;
use std::collections::HashMap;

/// Only academic identity leaves the page. Names, student numbers,
/// contacts and other personal rows are deliberately excluded.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Profile {
    department: String,
    /// `YYYY-MM-DD`.
    admitted_on: String,
    programme: String,
    entry_category: String,
}

impl Profile {
    /// The fields the store rests on are there and no longer than a name is.
    pub(super) fn check(&self) -> Result<(), SchoolParseError> {
        for field in [&self.department, &self.programme, &self.admitted_on] {
            if field.is_empty() || field.len() > 200 {
                return Err("kyomu academic profile is incomplete".into());
            }
        }
        NaiveDate::parse_from_str(&self.admitted_on, "%Y-%m-%d")
            .map_err(|_| "kyomu admission date is invalid")?;
        Ok(())
    }
}

pub(super) fn read_profile(document: &Html) -> Result<Profile, Incomplete> {
    let root = by_id(document, "ctl00_ContentPlaceHolder1_divMain")
        .ok_or("The academic profile page shape is unknown.")?;
    let (heading, table) =
        current_profile(root).ok_or("The current academic profile is missing.")?;

    let mut fields = HashMap::new();
    for row in table_rows(table) {
        let mut cells = cells(row).into_iter().map(clean_text);
        fields.insert(cells.next().unwrap_or_default(), cells.next().unwrap_or_default());
    }
    let field = |name: &str| fields.get(name).cloned().unwrap_or_default();
    let admitted = field("入学年月日");
    let is_dated =
        regex!(r"^[0-9]{4}/[0-9]{2}/[0-9]{2}$").is_some_and(|pattern| pattern.is_match(&admitted));
    if field("所属").is_empty() || !is_dated {
        return Err("The academic profile fields are incomplete.");
    }

    Ok(Profile {
        department: field("所属"),
        admitted_on: admitted.replace('/', "-"),
        programme: clean_text(heading)
            .replacen("【現在】", "", 1)
            .trim()
            .to_owned(),
        entry_category: field("入学試験区分"),
    })
}

/// The heading of the current profile and the table that follows it.
fn current_profile(root: ElementRef<'_>) -> Option<(ElementRef<'_>, ElementRef<'_>)> {
    let heading = select(root, "h2")
        .into_iter()
        .find(|node| text_content(*node).contains("【現在】"))?;
    let next = next_element_sibling(heading)?;
    let table = if is(next, "table") {
        next
    } else {
        first(next, "table")?
    };
    Some((heading, table))
}
