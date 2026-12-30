//! The timetable block of this school's LMS dashboard
//! (`data-block="tttimetable"`): the grid of a year and quarter, and the
//! choices the block offers.
use super::{child_elements, lms_path, select_all, text_of};
use app_rules::school::lms::is_lms_origin;
use scraper::{ElementRef, Html};
use url::Url;

/// The year and quarter choices of the timetable block, and the hidden
/// search flag its form posts back.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct TimetableFilters {
    pub years: Vec<Choice>,
    pub quarters: Vec<Choice>,
    pub search: String,
}

/// One option of the block's form: what it sends, and what it shows.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Choice {
    pub value: String,
    pub label: String,
}

/// The grid of one year and quarter.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct TimetableGrid {
    pub year: u32,
    pub quarter: u8,
    pub slots: Vec<Slot>,
    pub unscheduled: Vec<u64>,
}

/// A course in one cell of the grid: `day` 1 is Monday.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Slot {
    pub course: u64,
    pub day: u8,
    pub period: u8,
}

impl TimetableGrid {
    /// `2026-3Q`.
    pub(crate) fn term(&self) -> String {
        format!("{}-{}Q", self.year, self.quarter)
    }
}

fn timetable_block(page: &Html) -> Option<ElementRef<'_>> {
    select_all(page.root_element(), r#"[data-block="tttimetable"]"#)
        .into_iter()
        .next()
}

/// Rows of this table only, as `HTMLTableElement.rows` lists them.
fn table_rows(table: ElementRef<'_>) -> Vec<ElementRef<'_>> {
    let mut rows = Vec::new();
    for child in child_elements(table) {
        match child.value().name() {
            "tr" => rows.push(child),
            "thead" | "tbody" | "tfoot" => {
                rows.extend(child_elements(child).filter(|row| row.value().name() == "tr"))
            }
            _ => {}
        }
    }
    rows
}

fn row_cells(row: ElementRef<'_>) -> Vec<ElementRef<'_>> {
    child_elements(row)
        .filter(|cell| matches!(cell.value().name(), "td" | "th"))
        .collect()
}

/// The option a single `<select>` submits: the `selected` one, else the first.
fn selected_label(block: ElementRef<'_>, name: &str) -> String {
    let Some(select) = select_all(block, &format!(r#"select[name="{name}"]"#))
        .into_iter()
        .next()
    else {
        return String::new();
    };
    let options = select_all(select, "option");
    options
        .iter()
        .find(|option| option.value().attr("selected").is_some())
        .or_else(|| options.first())
        .map(|option| text_of(*option).trim().to_string())
        .unwrap_or_default()
}

fn course_link_id(link: ElementRef<'_>, page_url: &Url) -> Option<u64> {
    let url = page_url.join(link.value().attr("href")?).ok()?;
    if !is_lms_origin(&url) || url.path() != lms_path("course/view.php") {
        return None;
    }
    url.query_pairs()
        .find(|(key, _)| key == "id")
        .and_then(|(_, value)| value.parse::<u64>().ok())
        .filter(|id| *id > 0)
}

/// The grid of the selected year and quarter. `None` when the block is
/// missing or is not the shape this reader knows; one unknown row rejects the
/// whole grid.
pub(crate) fn read_timetable(html: &str, page_url: &Url) -> Option<TimetableGrid> {
    let page = Html::parse_document(html);
    let block = timetable_block(&page)?;
    let tables = select_all(block, "table");
    let (grid, other) = (*tables.first()?, *tables.get(1)?);
    let rows = table_rows(grid);
    if rows.len() < 2 || row_cells(rows[0]).len() < 6 {
        return None;
    }
    let year = selected_label(block, "year")
        .parse()
        .ok()
        .filter(|year| (2000..2100).contains(year))?;
    let quarter = Some(selected_label(block, "quota"))
        .filter(|quarter| matches!(quarter.as_str(), "1" | "2" | "3" | "4"))?
        .parse()
        .ok()?;

    let links = r#"a[href*="/course/view.php?id="]"#;
    let mut slots = Vec::new();
    for row in rows.iter().skip(1) {
        let cells = row_cells(*row);
        let period = cells
            .first()
            .and_then(|cell| text_of(*cell).trim().parse().ok())
            .filter(|period| (1..=12).contains(period))?;
        for (day, cell) in (1..=7).zip(cells.iter().skip(1)) {
            for link in select_all(*cell, links) {
                if let Some(course) = course_link_id(link, page_url) {
                    slots.push(Slot { course, day, period });
                }
            }
        }
    }
    let unscheduled = select_all(other, links)
        .into_iter()
        .filter_map(|link| course_link_id(link, page_url))
        .collect();

    Some(TimetableGrid {
        year,
        quarter,
        slots,
        unscheduled,
    })
}

/// The block's year and quarter choices; `None` without the block.
pub(crate) fn timetable_filters(html: &str) -> Option<TimetableFilters> {
    let page = Html::parse_document(html);
    let block = timetable_block(&page)?;
    let options = |name: &str, accept: fn(&str) -> bool| {
        select_all(block, &format!(r#"select[name="{name}"] option"#))
            .into_iter()
            .filter_map(|option| {
                let label = text_of(option).trim().to_string();
                accept(&label).then(|| {
                    let value = option.value().attr("value").unwrap_or(&label).to_string();
                    Choice { value, label }
                })
            })
            .collect::<Vec<_>>()
    };
    Some(TimetableFilters {
        years: options("year", |label| {
            label.len() == 4 && label.starts_with("20") && label.bytes().all(|b| b.is_ascii_digit())
        }),
        quarters: options("quota", |label| matches!(label, "1" | "2" | "3" | "4")),
        search: select_all(block, r#"input[name="search"]"#)
            .first()
            .and_then(|input| input.value().attr("value"))
            .unwrap_or_default()
            .to_string(),
    })
}

/// What an unreadable grid looked like, for the timetable error list.
pub(crate) fn timetable_shape(html: &str) -> String {
    let page = Html::parse_document(html);
    let Some(block) = timetable_block(&page) else {
        return "tables=0, rows=, selection=".into();
    };
    let tables = select_all(block, "table");
    let rows = tables
        .iter()
        .map(|table| table_rows(*table).len().to_string())
        .collect::<Vec<_>>()
        .join(",");
    let selection = select_all(block, "select")
        .into_iter()
        .map(|select| {
            let name = select.value().attr("name").unwrap_or_default();
            format!("{name}={}", selected_label(block, name))
        })
        .collect::<Vec<_>>()
        .join(",");
    format!("tables={}, rows={rows}, selection={selection}", tables.len())
}
