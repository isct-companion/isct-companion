//! The declaration page (科目から): the courses declared, by the unit they
//! count for.
use super::{
    course_rows::{course_tables, grid_rows, linked_course, quarters, Credits},
    html::{by_id, clean_text, explicit_empty_element, group, js_number, text_at},
    student_pages::Incomplete,
};
use scraper::{ElementRef, Html};
use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DeclaredCourse {
    offering_id: String,
    unit: String,
    /// The credits the page adds up for the unit, as `js_number` stores them.
    unit_total: Value,
    code: String,
    title: String,
    quarters: Vec<u32>,
    credits: Option<Credits>,
}

pub(super) fn read_declared(
    document: &Html,
    page: &url::Url,
) -> Result<Vec<DeclaredCourse>, Incomplete> {
    let tables = course_tables(document);
    if tables.is_empty() {
        return Err("The declared-course page shape is unknown.");
    }

    let mut courses = Vec::new();
    for table in &tables {
        let unit = table
            .attr("id")
            .and_then(|id| id.strip_suffix("_gvKamoku"))
            .unwrap_or_default();
        let unit_total = unit_total(document, unit);
        for row in grid_rows(*table) {
            let course = linked_course(row, page).ok_or("A declared-course row is incomplete.")?;
            courses.push(DeclaredCourse {
                offering_id: course
                    .offering_id
                    .ok_or("A declared-course identifier is invalid.")?,
                unit: unit.to_owned(),
                unit_total: unit_total.clone(),
                code: text_at(row, "span.resultUnitKamokuCodeSP"),
                title: course.title,
                quarters: course_quarters(row),
                credits: Credits::parse(&text_at(row, "span.resultUnitKamokuTaniSP")),
            });
        }
    }
    if courses.is_empty() && !tables.iter().any(|table| explicit_empty_element(*table)) {
        return Err("The declared-course list is incomplete.");
    }
    Ok(courses)
}

fn unit_total(document: &Html, unit: &str) -> Value {
    let sum = by_id(document, &format!("ctl00_ContentPlaceHolder1_{unit}_spanSum"))
        .map(clean_text)
        .unwrap_or_default();
    regex!(r"([0-9.]+)")
        .and_then(|pattern| pattern.captures(&sum))
        .map_or(Value::Null, |found| js_number(group(&found, 1)))
}

fn course_quarters(row: ElementRef<'_>) -> Vec<u32> {
    let range = text_at(row, "td.tdQ");
    regex!(r"^([1-4])(?:\s*-\s*([1-4]))?$")
        .and_then(|pattern| pattern.captures(&range))
        .map(|found| quarters(group(&found, 1), group(&found, 2)).collect())
        .unwrap_or_default()
}
