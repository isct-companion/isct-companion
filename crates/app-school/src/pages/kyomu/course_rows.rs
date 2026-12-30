//! What the registration and declaration pages list of a course in the same
//! way.
use super::html::{
    clean, clean_text, explicit_empty_element, first, group, js_number, jwc, nine_digits, select,
};
use scraper::{ElementRef, Html};
use serde::Serialize;
use serde_json::Value;

/// A registration requirement mark such as `A (◎)`, or the raw text.
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub(crate) enum Requirement {
    Marked { category: String, mark: Mark },
    Raw { raw: String },
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Mark {
    Required,
    Recommended,
    Elective,
}

impl Requirement {
    pub(super) fn parse(raw: &str) -> Self {
        let raw = clean(raw);
        let found =
            regex!(r"^([A-Z])\s*\((◎|○|選択)\)$").and_then(|pattern| pattern.captures(&raw));
        let Some(found) = found else {
            return Self::Raw { raw };
        };
        Self::Marked {
            category: group(&found, 1).to_owned(),
            mark: match group(&found, 2) {
                "◎" => Mark::Required,
                "○" => Mark::Recommended,
                _ => Mark::Elective,
            },
        }
    }
}

/// `[2-1-0]`: lecture, exercise and lab credits, each a number as `js_number`
/// stores it.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct Credits {
    lecture: Value,
    exercise: Value,
    lab: Value,
}

impl Credits {
    pub(super) fn parse(raw: &str) -> Option<Self> {
        let found =
            regex!(r"\[\s*([0-9.]+)-([0-9.]+)-([0-9.]+)\s*\]").and_then(|p| p.captures(raw))?;
        Some(Self {
            lecture: js_number(group(&found, 1)),
            exercise: js_number(group(&found, 2)),
            lab: js_number(group(&found, 3)),
        })
    }
}

/// One line of a course's times.
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub(crate) enum Time {
    Weekly {
        /// `1Q`.
        quarter: String,
        day: String,
        periods: Vec<u64>,
        room: String,
    },
    /// A line of another form, as the page has it.
    Raw { raw: String },
}

/// `1-2Q: 月 3-4 (room)` lines expanded per quarter; other lines stay raw.
pub(super) fn read_times(lines: &[String]) -> Vec<Time> {
    lines
        .iter()
        .flat_map(|line| {
            weekly_times(line).unwrap_or_else(|| vec![Time::Raw { raw: line.clone() }])
        })
        .collect()
}

fn weekly_times(line: &str) -> Option<Vec<Time>> {
    let found = regex!(
        r"^([1-4])(?:\s*[~〜-]\s*([1-4]))?Q[:：]\s*([月火水木金土日])\s*([0-9]+)\s*[-–〜~]\s*([0-9]+)"
    )?
    .captures(line)?;
    let first: u64 = group(&found, 4).parse().ok()?;
    let last: u64 = group(&found, 5).parse().ok()?;
    // School periods are single digits; an absurd range is kept raw
    // rather than expanded.
    if last > first + 24 {
        return None;
    }

    let rest = clean(line.get(found.get(0)?.end()..).unwrap_or_default());
    let room = rest
        .strip_prefix('(')
        .and_then(|inner| inner.strip_suffix(')'))
        .unwrap_or(&rest);
    let times = quarters(group(&found, 1), group(&found, 2)).map(|quarter| Time::Weekly {
        quarter: format!("{quarter}Q"),
        day: group(&found, 3).to_owned(),
        periods: (first..=last).collect(),
        room: room.to_owned(),
    });
    Some(times.collect())
}

/// The quarters of a range such as `1-2`; `to` is empty for a single one.
pub(super) fn quarters(from: &str, to: &str) -> std::ops::RangeInclusive<u32> {
    let from = from.parse().unwrap_or(0);
    let to = if to.is_empty() {
        from
    } else {
        to.parse().unwrap_or(0)
    };
    from..=to
}

pub(super) fn course_tables(document: &Html) -> Vec<ElementRef<'_>> {
    select(document.root_element(), r#"table[id^="kamokuUnit_"][id$="_gvKamoku"]"#)
}

/// Data rows of a GridView: every row after the first that has a cell with
/// text and is not the explicit empty-data row.
pub(super) fn grid_rows(table: ElementRef<'_>) -> Vec<ElementRef<'_>> {
    select(table, "tr")
        .into_iter()
        .skip(1)
        .filter(|row| {
            !explicit_empty_element(*row)
                && first(*row, "td").is_some()
                && !clean_text(*row).is_empty()
        })
        .collect()
}

/// The course a grid row links to.
pub(super) struct LinkedCourse {
    /// `None` when the link carries no official nine-digit id.
    pub(super) offering_id: Option<String>,
    pub(super) title: String,
}

pub(super) fn linked_course(row: ElementRef<'_>, page: &url::Url) -> Option<LinkedCourse> {
    let link = first(row, "a.kamokuGridKamokuName")?;
    Some(LinkedCourse {
        offering_id: Some(jwc(page, link.attr("href"))).filter(|id| nine_digits(id)),
        title: clean_text(link),
    })
}
