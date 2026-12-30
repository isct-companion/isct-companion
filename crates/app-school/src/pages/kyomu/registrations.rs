//! 科目から: the courses registered for the period, their state and quarters.
use super::{
    course_rows::{course_tables, credits, grid_rows, requirement, schedule},
    html::{
        by_id, cells, clean, clean_text, closest, explicit_empty_element, first, group, has_class,
        is, jwc, lines, nine_digits, select, table_rows, text_at,
    },
    student_pages::{complete, Read},
};
use scraper::{ElementRef, Html};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

pub(super) fn registrations(document: &Html, base: Option<&url::Url>) -> Read {
    let root = document.root_element();
    by_id(document, "divSinkokuStatus").ok_or("The registration page shape is unknown.")?;
    let timetable = first(root, "table#timetable");
    let list_tables = course_tables(document);
    let Some(timetable) = timetable.filter(|_| !list_tables.is_empty()) else {
        return Err("The registration course area is missing.");
    };
    let raw_state = text_at(root, "#ctl00_ContentPlaceHolder1_ctl00_lblStatus2");
    let mut seen = HashSet::new();
    let mut timetable_index = HashMap::new();
    let mut courses: Vec<Value> = Vec::new();
    for block in select(root, "table#timetable [data-jwc]") {
        let offering_id = clean(block.attr("data-jwc").unwrap_or(""));
        if !nine_digits(&offering_id) {
            return Err("A registration course identifier is invalid.");
        }
        if let Some(index) = timetable_index.get(&offering_id).copied() {
            // A course in several cells: later cells may name the room of a
            // slot the first cell listed without one.
            let entries = schedule(&timetable_times(block));
            let rows = courses
                .get_mut(index)
                .and_then(|course: &mut Value| course.get_mut("schedule"))
                .and_then(Value::as_array_mut);
            if let Some(rows) = rows {
                for entry in entries {
                    let Some(room) = entry
                        .get("room")
                        .and_then(Value::as_str)
                        .filter(|room| !room.is_empty())
                    else {
                        continue;
                    };
                    if let Some(twin) = rows.iter_mut().find(|row| {
                        row.get("quarter") == entry.get("quarter")
                            && row.get("day") == entry.get("day")
                            && row.get("periods") == entry.get("periods")
                    }) {
                        twin["room"] = room.into();
                    }
                }
            }
            continue;
        }
        seen.insert(offering_id.clone());
        timetable_index.insert(offering_id.clone(), courses.len());
        let cell = closest(block, |element| is(element, "td"));
        let marked = |class: &str| {
            has_class(block, class) || cell.is_some_and(|cell| has_class(cell, class))
        };
        let course_state = if marked("timetableError") {
            "rejected"
        } else if [
            "timetableAlert1",
            "timetableAlert2",
            "timetableAlert3",
            "timetableAlert22",
        ]
        .iter()
        .any(|class| marked(class))
        {
            "needs-approval"
        } else if marked("timetableUnchecked") {
            "needs-check"
        } else {
            "registrable"
        };
        courses.push(json!({
            "offeringId": offering_id,
            "title": text_at(block, ".ttKamokuName a"),
            "code": text_at(block, ".ttSinkokuNo"),
            "instructor": text_at(block, ".ttKyoin"),
            "schedule": schedule(&timetable_times(block)),
            "requirement": requirement(&text_at(block, ".ttSuisho")),
            "courseState": course_state,
            "declaredOnly": false,
        }));
    }
    for table in &list_tables {
        let headers: Vec<String> = select(*table, "tr:first-child th")
            .into_iter()
            .map(clean_text)
            .collect();
        // An empty GridView renders only its empty-data row, without a header.
        if headers.is_empty() && table_rows(*table).len() == 1 && explicit_empty_element(*table) {
            continue;
        }
        if !headers.iter().any(|header| header.contains("授業担当教員"))
            || !headers.iter().any(|header| header.contains("備考"))
        {
            return Err("A registration list header is incomplete.");
        }
        for row in grid_rows(*table) {
            let link = first(row, "a.kamokuGridKamokuName")
                .ok_or("A registration list row is incomplete.")?;
            let offering_id = jwc(base, link.attr("href"));
            if !nine_digits(&offering_id) {
                return Err("A registration list identifier is invalid.");
            }
            if !seen.insert(offering_id.clone()) {
                continue;
            }
            let values: Vec<String> = cells(row).into_iter().map(clean_text).collect();
            let at = |label: &str| {
                headers
                    .iter()
                    .position(|header| header.contains(label))
                    .and_then(|index| values.get(index))
                    .cloned()
                    .unwrap_or_default()
            };
            let times = first(row, "td.tdYoubi");
            courses.push(json!({
                "offeringId": offering_id,
                "title": clean_text(link),
                "code": text_at(row, "span.resultUnitKamokuCodeSP"),
                "instructor": at("授業担当教員"),
                "schedule": schedule(&lines(times)),
                "declaredOnly": times.map(clean_text).unwrap_or_default() == "申告専用",
                "requirement": requirement(&at("備考")),
                "credits": credits(&text_at(row, "span.resultUnitKamokuTaniSP")),
            }));
        }
    }
    let saved_raw = text_at(root, "#ctl00_ContentPlaceHolder1_ctl00_lblStatus3");
    let saved_at = regex!(r"([0-9]{4})/([0-9]{2})/([0-9]{2})\s+([0-9]{2}):([0-9]{2}):([0-9]{2})")
        .and_then(|pattern| pattern.captures(&saved_raw))
        .map_or(Value::Null, |found| {
            format!(
                "{}-{}-{}T{}:{}:{}+09:00",
                group(&found, 1),
                group(&found, 2),
                group(&found, 3),
                group(&found, 4),
                group(&found, 5),
                group(&found, 6)
            )
            .into()
        });
    if courses.is_empty()
        && !explicit_empty_element(timetable)
        && !list_tables
            .iter()
            .any(|table| explicit_empty_element(*table))
    {
        return Err("The empty registration list is not explicit.");
    }
    let quarters: Vec<String> = by_id(document, "rdoQAll")
        .and_then(|radio| radio.parent().and_then(ElementRef::wrap))
        .map(clean_text)
        .unwrap_or_default()
        .chars()
        .filter(|c| ('1'..='4').contains(c))
        .map(|quarter| format!("{quarter}Q"))
        .collect();
    let empty = courses.is_empty();
    complete(
        "registration-page",
        json!({
            "state": {
                "state": registration_state(&raw_state),
                "raw": raw_state,
                "savedAt": saved_at,
            },
            "courses": courses,
            "quarters": quarters,
        }),
        empty,
    )
}

fn registration_state(raw: &str) -> &'static str {
    match raw {
        "一時保存" => "saved",
        "要エラーチェック" => "needs-check",
        "本登録可能" => "registrable",
        "承認待ち" | "要承認申請" | "承認待ち / 要承認申請" | "承認待ち/要承認申請" => {
            "needs-approval"
        }
        "本登録不可" => "rejected",
        "本登録" | "本登録済" => "registered",
        _ => "unknown",
    }
}

fn timetable_times(block: ElementRef<'_>) -> Vec<String> {
    lines(first(block, ".ttYoubi").or_else(|| first(block, ".ttYoubi2")))
}
