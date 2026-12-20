//! The timetable block of this school's LMS dashboard
//! (`data-block="tttimetable"`): the grid of a year and quarter, and the
//! choices the block offers.
use super::{child_elements, lms_path, select_all, text_of};
use app_rules::school::lms::is_lms_origin;
use scraper::{ElementRef, Html};
use serde_json::{json, Value};
use url::Url;

/// The year and quarter choices of the timetable block, and the hidden
/// search flag its form posts back.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct TimetableFilters {
    /// `(value, label)` of every offered year.
    pub years: Vec<(String, String)>,
    /// `(value, label)` of every offered quarter.
    pub quarters: Vec<(String, String)>,
    pub search: String,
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

/// The grid of the selected year and quarter, in the raw shape
/// `validate_enrolment` accepts: `{year, quarter, slots:[{courseId, day,
/// period}], unscheduled}`. `None` when the block is missing or is not the
/// shape this reader knows; one unknown row rejects the whole grid.
pub(crate) fn read_timetable(html: &str, page_url: &Url) -> Option<Value> {
    let page = Html::parse_document(html);
    let block = timetable_block(&page)?;
    let tables = select_all(block, "table");
    let (grid, other) = (*tables.first()?, *tables.get(1)?);
    let rows = table_rows(grid);
    if rows.len() < 2 || row_cells(rows[0]).len() < 6 {
        return None;
    }
    let year = selected_label(block, "year")
        .parse::<u64>()
        .ok()
        .filter(|year| (2000..2100).contains(year))?;
    let quarter = selected_label(block, "quota");
    if !matches!(quarter.as_str(), "1" | "2" | "3" | "4") {
        return None;
    }
    let links = r#"a[href*="/course/view.php?id="]"#;
    let mut slots = Vec::new();
    for row in rows.iter().skip(1) {
        let cells = row_cells(*row);
        let period = cells
            .first()
            .and_then(|cell| text_of(*cell).trim().parse::<u64>().ok())
            .filter(|period| (1..=12).contains(period))?;
        for (index, cell) in cells.iter().skip(1).enumerate().take(7) {
            for link in select_all(*cell, links) {
                if let Some(id) = course_link_id(link, page_url) {
                    slots.push(json!({"courseId": id, "day": index + 1, "period": period}));
                }
            }
        }
    }
    let unscheduled: Vec<u64> = select_all(other, links)
        .into_iter()
        .filter_map(|link| course_link_id(link, page_url))
        .collect();
    Some(json!({"year": year, "quarter": quarter, "slots": slots, "unscheduled": unscheduled}))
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
                    (value, label)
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
    format!(
        "tables={}, rows={rows}, selection={selection}",
        tables.len()
    )
}
