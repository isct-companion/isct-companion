//! GPA: the summary over all courses and by term.
use super::{
    html::{
        by_id, clean, clean_text, explicit_empty_element, first, group, matrix, select, table_data,
    },
    student_pages::Incomplete,
};
use scraper::{ElementRef, Html};
use serde::Serialize;

/// The text of a table's cells, row by row.
type Cells = Vec<Vec<String>>;

#[derive(Clone, Debug, Serialize)]
pub(crate) struct GpaSummary {
    pub(super) categories: Vec<GpaCategory>,
    /// The summary tables, the one over all courses first.
    pub(super) overall: Vec<Cells>,
    pub(super) terms: Cells,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct GpaCategory {
    code: String,
    name: String,
}

pub(super) fn read_gpa(document: &Html) -> Result<GpaSummary, Incomplete> {
    let root = document.root_element();
    let mut overall: Vec<Cells> = select(root, "table.tblGPASummary.mediaPC")
        .into_iter()
        .map(matrix)
        .collect();
    let Some(over_all_courses) = overall.iter().position(is_over_all_courses) else {
        if by_id(document, "ctl00_ContentPlaceHolder1").is_some_and(explicit_empty_element) {
            return Ok(GpaSummary {
                categories: Vec::new(),
                overall: Vec::new(),
                terms: Vec::new(),
            });
        }
        return Err("The GPA page shape is unknown.");
    };
    overall[..=over_all_courses].rotate_right(1);

    Ok(GpaSummary {
        terms: read_terms(root)?,
        categories: read_categories(root),
        overall,
    })
}

fn is_over_all_courses(table: &Cells) -> bool {
    let cells: Vec<&str> = table.iter().flatten().map(String::as_str).collect();
    let content = clean(&cells.join(" "));
    ["全ての科目", "GPA", "修得済単位"]
        .iter()
        .all(|word| content.contains(word))
}

fn read_terms(root: ElementRef<'_>) -> Result<Cells, Incomplete> {
    let node = first(root, "table.tblQ").ok_or("The GPA term table is missing.")?;
    let table = table_data(node, 0);
    let names_term = table.headers.iter().any(|header| {
        regex!(r"修得時期|年度|学期").is_some_and(|pattern| pattern.is_match(header))
    });
    if table.column("GPA").is_none() || !names_term {
        return Err("The GPA term table is incomplete.");
    }
    let terms: Cells = table
        .rows
        .into_iter()
        .filter(|row| row.iter().any(|cell| !cell.is_empty()))
        .collect();
    if terms.is_empty() && !explicit_empty_element(node) {
        return Err("The GPA term list has no explicit rows.");
    }
    Ok(terms)
}

fn read_categories(root: ElementRef<'_>) -> Vec<GpaCategory> {
    select(root, r#"h3[id$="_h3"]"#)
        .into_iter()
        .filter_map(|heading| {
            let id = heading.attr("id")?;
            let found = regex!(r"resultUnit_([0-9]+)_h3$")?.captures(id)?;
            Some(GpaCategory {
                code: group(&found, 1).to_owned(),
                name: clean_text(heading),
            })
        })
        .collect()
}
