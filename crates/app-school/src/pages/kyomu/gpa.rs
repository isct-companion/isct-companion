//! GPA: the summary over all courses and by term.
use super::{
    html::{
        by_id, clean, clean_text, explicit_empty_element, first, group, matrix, select, table_data,
    },
    student_pages::{complete, Read},
};
use scraper::Html;
use serde_json::{json, Value};

pub(super) fn gpa(document: &Html) -> Read {
    let root = document.root_element();
    let mut candidates: Vec<Vec<Vec<String>>> = select(root, "table.tblGPASummary.mediaPC")
        .into_iter()
        .map(matrix)
        .collect();
    let overall_at = candidates.iter().position(|table| {
        let content = clean(
            &table
                .iter()
                .flatten()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(" "),
        );
        content.contains("全ての科目") && content.contains("GPA") && content.contains("修得済単位")
    });
    let Some(overall_at) = overall_at else {
        if by_id(document, "ctl00_ContentPlaceHolder1").is_some_and(explicit_empty_element) {
            return complete(
                "gpa-summary",
                json!({ "categories": [], "overall": [], "terms": [] }),
                true,
            );
        }
        return Err("The GPA page shape is unknown.");
    };
    let summary = candidates.remove(overall_at);
    let mut overall = vec![summary];
    overall.extend(candidates);
    let term_table = first(root, "table.tblQ").ok_or("The GPA term table is missing.")?;
    let term_page = table_data(term_table, 0);
    if !term_page
        .headers
        .iter()
        .any(|header| header.contains("GPA"))
        || !term_page.headers.iter().any(|header| {
            regex!(r"修得時期|年度|学期").is_some_and(|pattern| pattern.is_match(header))
        })
    {
        return Err("The GPA term table is incomplete.");
    }
    let terms: Vec<Vec<String>> = term_page
        .rows
        .into_iter()
        .filter(|row| row.iter().any(|cell| !cell.is_empty()))
        .collect();
    if terms.is_empty() && !explicit_empty_element(term_table) {
        return Err("The GPA term list has no explicit rows.");
    }
    let categories: Vec<Value> = select(root, r#"h3[id$="_h3"]"#)
        .into_iter()
        .filter_map(|heading| {
            let id = heading.attr("id")?;
            let found = regex!(r"resultUnit_([0-9]+)_h3$")?.captures(id)?;
            Some(json!({ "code": group(&found, 1), "name": clean_text(heading) }))
        })
        .collect();
    complete(
        "gpa-summary",
        json!({ "categories": categories, "overall": overall, "terms": terms }),
        false,
    )
}
