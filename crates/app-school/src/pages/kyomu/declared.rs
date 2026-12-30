//! 申告: the courses declared, by the unit they count for.
use super::{
    course_rows::{course_tables, credits, grid_rows},
    html::{
        by_id, clean_text, explicit_empty_element, first, group, js_number, jwc, nine_digits,
        text_at,
    },
    student_pages::{complete, Read},
};
use scraper::Html;
use serde_json::{json, Value};

pub(super) fn declared(document: &Html, base: Option<&url::Url>) -> Read {
    let tables = course_tables(document);
    if tables.is_empty() {
        return Err("The declared-course page shape is unknown.");
    }
    let mut courses = Vec::new();
    for table in &tables {
        let unit = table
            .attr("id")
            .unwrap_or("")
            .strip_suffix("_gvKamoku")
            .unwrap_or("")
            .to_string();
        let sum_text = by_id(document, &format!("ctl00_ContentPlaceHolder1_{unit}_spanSum"))
            .map(clean_text)
            .unwrap_or_default();
        let unit_total = regex!(r"([0-9.]+)")
            .and_then(|pattern| pattern.captures(&sum_text))
            .map_or(Value::Null, |found| js_number(group(&found, 1)));
        for row in grid_rows(*table) {
            let link = first(row, "a.kamokuGridKamokuName")
                .ok_or("A declared-course row is incomplete.")?;
            let offering_id = jwc(base, link.attr("href"));
            if !nine_digits(&offering_id) {
                return Err("A declared-course identifier is invalid.");
            }
            let range = text_at(row, "td.tdQ");
            let quarters: Vec<u32> = regex!(r"^([1-4])(?:\s*-\s*([1-4]))?$")
                .and_then(|pattern| pattern.captures(&range))
                .map(|found| {
                    let from = group(&found, 1).parse::<u32>().unwrap_or(0);
                    let to = match group(&found, 2) {
                        "" => from,
                        to => to.parse::<u32>().unwrap_or(0),
                    };
                    (from..=to).collect()
                })
                .unwrap_or_default();
            courses.push(json!({
                "offeringId": offering_id,
                "unit": unit,
                "unitTotal": unit_total,
                "code": text_at(row, "span.resultUnitKamokuCodeSP"),
                "title": clean_text(link),
                "quarters": quarters,
                "credits": credits(&text_at(row, "span.resultUnitKamokuTaniSP")),
            }));
        }
    }
    if courses.is_empty() && !tables.iter().any(|table| explicit_empty_element(*table)) {
        return Err("The declared-course list is incomplete.");
    }
    let empty = courses.is_empty();
    complete("declared-course-tables", json!({ "courses": courses }), empty)
}
