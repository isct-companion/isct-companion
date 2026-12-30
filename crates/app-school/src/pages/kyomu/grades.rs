//! 成績一覧: the results, grouped for a 学士 account, in two flat lists for a
//! 修士 one.
use super::{
    course_rows::grid_rows,
    html::{
        by_id, clean_text, explicit_empty, explicit_empty_element, first, heading_before, is,
        js_number, select, table_data, text_at,
    },
    student_pages::{complete, Read},
};
use scraper::Html;
use serde_json::{json, Value};
use std::collections::HashSet;

pub(super) fn grades(document: &Html) -> Read {
    let root = document.root_element();
    let mut groups: Vec<Value> = Vec::new();
    let mut category = String::new();
    let mut grouped_count = 0;
    let mut awaiting_group = false;
    for node in select(root, r#"h3[id$="_h3"], table[id$="_grid"]"#) {
        if is(node, "h3") {
            if awaiting_group {
                return Err("A grade group has no result table.");
            }
            category = clean_text(node);
            awaiting_group = true;
            continue;
        }
        let page = table_data(node, 0);
        if category.is_empty()
            || !awaiting_group
            || !page
                .headers
                .iter()
                .any(|header| header.contains("授業科目"))
            || !page.headers.iter().any(|header| header.contains("成績"))
        {
            return Err("A grouped grade table is incomplete.");
        }
        grouped_count += 1;
        awaiting_group = false;
        let mut rows = Vec::new();
        for row in grid_rows(node) {
            let title = text_at(row, "td.resultUnitKamokuName");
            if title.is_empty() {
                return Err("A grouped grade row is incomplete.");
            }
            let code = match text_at(row, "td.resultUnitSuisho + td.mediaPC") {
                code if code.is_empty() => text_at(row, "span.resultUnitKamokuCodeSP"),
                code => code,
            };
            let mut entry = json!({
                "title": title,
                "code": code,
                "recommended": text_at(row, "td.resultUnitSuisho"),
                "credits": text_at(row, "td.resultUnitTani"),
                "result": text_at(row, "td.resultUnitSeiseki"),
                "quarter": select(row, r#"[class*="tdQuarter"]"#)
                    .into_iter()
                    .map(clean_text)
                    .collect::<Vec<_>>()
                    .join(" "),
                "completed": text_at(row, "td.resultUnitYG span.mediaPC"),
            });
            if let Some(sort) = first(row, "td.resultUnitTani")
                .and_then(|cell| cell.attr("data-sort"))
                .filter(|sort| !sort.trim().is_empty())
            {
                entry["effectiveCredits"] = js_number(sort);
            }
            rows.push(entry);
        }
        if rows.is_empty() && !explicit_empty_element(node) {
            return Err("A grouped grade table has no explicit rows.");
        }
        groups.push(json!({ "category": category, "rows": rows }));
    }
    if awaiting_group {
        return Err("A grade group has no result table.");
    }
    if grouped_count > 0 {
        let empty = groups
            .iter()
            .all(|group| group["rows"].as_array().is_none_or(Vec::is_empty));
        return complete("undergraduate-grouped", json!({ "groups": groups }), empty);
    }

    let mut flat_groups: Vec<(&'static str, Value)> = Vec::new();
    for table in select(root, "table") {
        if first(table, "table").is_some() {
            continue;
        }
        let page = table_data(table, 0);
        let column = |label: &str| {
            page.headers
                .iter()
                .position(|header| header.contains(label))
        };
        let columns = [
            column("授業科目名"),
            column("授業担当教員"),
            column("単位"),
            column("成績"),
            column("修得時期"),
        ];
        let recognized: Vec<usize> = columns.iter().flatten().copied().collect();
        if recognized.is_empty() {
            continue;
        }
        let distinct: HashSet<_> = recognized.iter().collect();
        if recognized.len() != columns.len() || distinct.len() != columns.len() {
            return Err("A flat grade table is incomplete.");
        }
        let label = heading_before(document, table);
        let section = if label.contains("大学院科目") {
            "graduate"
        } else if label.contains("学部科目") {
            "undergraduate"
        } else {
            return Err("A flat grade table has no recognized section label.");
        };
        let value = |row: &[String], index: usize| {
            recognized
                .get(index)
                .and_then(|column| row.get(*column))
                .cloned()
                .unwrap_or_default()
        };
        let rows: Vec<Value> = page
            .rows
            .iter()
            .filter(|row| {
                row.iter().any(|cell| !cell.is_empty()) && !explicit_empty(&row.join(" "))
            })
            .map(|row| {
                json!({
                    "title": value(row, 0),
                    "instructor": value(row, 1),
                    "credits": value(row, 2),
                    "result": value(row, 3),
                    "completed": value(row, 4),
                })
            })
            .collect();
        if rows
            .iter()
            .any(|row| row["title"].as_str().is_none_or(str::is_empty))
        {
            return Err("A flat grade row has no course title.");
        }
        if rows.is_empty() && !explicit_empty_element(table) {
            return Err("A flat grade table has no explicit rows.");
        }
        flat_groups.push((section, json!({ "section": section, "category": label, "rows": rows })));
    }
    let sections: HashSet<&str> = flat_groups.iter().map(|(section, _)| *section).collect();
    if flat_groups.len() == 2 && sections.contains("graduate") && sections.contains("undergraduate")
    {
        let empty = flat_groups
            .iter()
            .all(|(_, group)| group["rows"].as_array().is_none_or(Vec::is_empty));
        let groups: Vec<Value> = flat_groups.into_iter().map(|(_, group)| group).collect();
        return complete("graduate-flat", json!({ "groups": groups }), empty);
    }
    if by_id(document, "ctl00_ContentPlaceHolder1").is_some_and(explicit_empty_element) {
        return complete("graduate-flat", json!({ "groups": [] }), true);
    }
    Err("The grade page shape is unknown.")
}
