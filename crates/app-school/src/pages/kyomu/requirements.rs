//! 卒業要件 and 修了要件: what is required and what is earned.
use super::{
    html::{
        corner_depth, explicit_empty, explicit_empty_element, first, has_class, heading_before,
        matrix, select, table_data, thead_rows,
    },
    student_pages::Incomplete,
};
use scraper::{ElementRef, Html};
use serde::Serialize;

/// One requirement table, in the undergraduate layout's shape: header
/// `n + 1` names value `n` of every row.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct RequirementTable {
    headers: Vec<String>,
    pub(super) rows: Vec<RequirementRow>,
}

/// Its values are one per header after the corner.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct RequirementRow {
    label: String,
    values: Vec<String>,
}

/// How a requirement table is laid out, told by what the table itself shows.
/// Each layout is read only on its own evidence; a table that shows none is
/// refused rather than guessed at.
#[derive(Debug, Eq, PartialEq)]
enum Layout {
    /// The undergraduate page: a column per category, a row per measure
    /// (卒業要件, 修得済単位), named in the first cell.
    ByMeasure,
    /// The master's page (修了要件 <コース>): the measures head the columns
    /// from `split` on, and each row is a category named by the cells before.
    ByCategory { split: usize },
    /// The master's page lists the GA earned under its own heading, in a
    /// headerless table of codes (`GA0M`).
    EarnedGa,
    /// Fewer than two columns and not the GA list.
    NoHeader,
    /// No row and no header names a measure.
    Unknown,
}

pub(super) fn read_requirements(document: &Html) -> Result<Vec<RequirementTable>, Incomplete> {
    let root = first(document.root_element(), "div.tableSet02Tbl")
        .ok_or("The requirement page shape is unknown.")?;

    let mut tables = Vec::new();
    for table in select(root, "table") {
        if !has_class(table, "tblYouken") {
            return Err("An unknown requirement table is present.");
        }
        let table = read_table(document, table)?;
        if table.rows.iter().any(|row| row.label.is_empty()) {
            return Err("A requirement row has no label.");
        }
        tables.push(table);
    }
    if tables.is_empty() && !explicit_empty_element(root) {
        return Err("The requirement page shape is unknown.");
    }
    Ok(tables)
}

fn read_table(document: &Html, table: ElementRef<'_>) -> Result<RequirementTable, Incomplete> {
    let header_rows = match thead_rows(table) {
        0 => corner_depth(&matrix(table)),
        rows => rows,
    };
    let page = table_data(table, header_rows);
    let rows: Vec<&[String]> = page.filled_rows().collect();
    match classify(document, table, &page.headers, &rows) {
        Layout::ByMeasure => Ok(by_measure(&page.headers, &rows)),
        Layout::ByCategory { split } => Ok(by_category(&page.headers, &rows, split)),
        Layout::EarnedGa => Ok(earned_ga(table)),
        Layout::NoHeader => Err("A requirement table has no semantic header."),
        Layout::Unknown => Err("A requirement table has no recognized rows."),
    }
}

/// The layout of `table`, whose header row is `headers` and whose non-empty
/// data rows are `rows`. A measure in a row's first cell wins over one in the
/// headers; no live page has both.
fn classify(
    document: &Html,
    table: ElementRef<'_>,
    headers: &[String],
    rows: &[&[String]],
) -> Layout {
    if heading_before(document, table) == "修得済GA" {
        return Layout::EarnedGa;
    }
    if headers.len() < 2 {
        return Layout::NoHeader;
    }
    if rows
        .iter()
        .any(|row| row.first().is_some_and(|label| is_measure(label)))
    {
        return Layout::ByMeasure;
    }
    // The leading columns share the corner's header (an empty cell spanning
    // them on the live page); the measures follow.
    let corner = &headers[0];
    match headers.iter().position(|header| header != corner) {
        Some(split)
            if !is_measure(corner) && headers[split..].iter().any(|header| is_measure(header)) =>
        {
            Layout::ByCategory { split }
        }
        _ => Layout::Unknown,
    }
}

fn is_measure(text: &str) -> bool {
    regex!(r"(?:卒業|修了)要件|修得済単位").is_some_and(|pattern| pattern.is_match(text))
}

/// `Layout::ByMeasure`: the first cell names the row, the rest are its values
/// under the headers as they are.
fn by_measure(headers: &[String], rows: &[&[String]]) -> RequirementTable {
    let rows = rows.iter().map(|row| RequirementRow {
        label: row.first().cloned().unwrap_or_default(),
        values: row.iter().skip(1).cloned().collect(),
    });
    RequirementTable {
        headers: headers.to_vec(),
        rows: rows.collect(),
    }
}

/// `Layout::ByCategory`: a row's label is its cells before `split`, distinct
/// and joined with " / " (`教養科目群 / 文系教養科目（400番台）`; one cell when
/// they span across, as `合計<A+B+C>` does), so two rows of one group never
/// share a label. The headers come back as the corner plus the measures.
fn by_category(headers: &[String], rows: &[&[String]], split: usize) -> RequirementTable {
    let label = |row: &[String]| {
        let mut parts: Vec<&str> = Vec::new();
        for cell in row.iter().take(split) {
            if !cell.is_empty() && !parts.contains(&cell.as_str()) {
                parts.push(cell);
            }
        }
        parts.join(" / ")
    };
    let rows = rows.iter().map(|row| RequirementRow {
        label: label(row),
        values: row.iter().skip(split).cloned().collect(),
    });
    let corner = headers.iter().take(1);
    RequirementTable {
        headers: corner.chain(&headers[split..]).cloned().collect(),
        rows: rows.collect(),
    }
}

/// `Layout::EarnedGa`: the codes in the table, distinct, as one row.
fn earned_ga(table: ElementRef<'_>) -> RequirementTable {
    let mut codes: Vec<String> = Vec::new();
    for cell in matrix(table).into_iter().flatten() {
        if !cell.is_empty() && !explicit_empty(&cell) && !codes.contains(&cell) {
            codes.push(cell);
        }
    }
    RequirementTable {
        headers: vec![String::new(), "修得済GA".into()],
        rows: vec![RequirementRow {
            label: "修得済GA".into(),
            values: vec![codes.join(" ")],
        }],
    }
}
