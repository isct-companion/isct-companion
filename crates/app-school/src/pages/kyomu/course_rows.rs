//! What the registration and declaration pages list of a course in the same
//! way.
use super::html::{clean, clean_text, explicit_empty_element, first, group, js_number, select};
use scraper::{ElementRef, Html};
use serde_json::{json, Value};

/// A registration requirement mark such as `A (◎)`, or the raw text.
pub(super) fn requirement(raw: &str) -> Value {
    let raw = clean(raw);
    match regex!(r"^([A-Z])\s*\((◎|○|選択)\)$").and_then(|pattern| pattern.captures(&raw)) {
        Some(found) => json!({
            "category": group(&found, 1),
            "mark": match group(&found, 2) {
                "◎" => "required",
                "○" => "recommended",
                _ => "elective",
            },
        }),
        None => json!({ "raw": raw }),
    }
}

/// `[2-1-0]` lecture/exercise/lab credits, or null.
pub(super) fn credits(raw: &str) -> Value {
    regex!(r"\[\s*([0-9.]+)-([0-9.]+)-([0-9.]+)\s*\]")
        .and_then(|pattern| pattern.captures(raw))
        .map_or(Value::Null, |found| {
            json!({
                "lecture": js_number(group(&found, 1)),
                "exercise": js_number(group(&found, 2)),
                "lab": js_number(group(&found, 3)),
            })
        })
}

/// `1-2Q: 月 3-4 (room)` lines expanded per quarter; other lines stay raw.
pub(super) fn schedule(rows: &[String]) -> Vec<Value> {
    let Some(pattern) = regex!(
        r"^([1-4])(?:\s*[~〜-]\s*([1-4]))?Q[:：]\s*([月火水木金土日])\s*([0-9]+)\s*[-–〜~]\s*([0-9]+)"
    ) else {
        return rows.iter().map(|part| json!({ "raw": part })).collect();
    };
    let mut out = Vec::new();
    for part in rows {
        let Some(found) = pattern.captures(part) else {
            out.push(json!({ "raw": part }));
            continue;
        };
        let from = group(&found, 1).parse::<u32>().unwrap_or(0);
        let to = match group(&found, 2) {
            "" => from,
            to => to.parse::<u32>().unwrap_or(0),
        };
        let (first, last) = (group(&found, 4).parse::<u64>(), group(&found, 5).parse::<u64>());
        // School periods are single digits; an absurd range is kept raw
        // rather than expanded.
        let (Ok(first), Ok(last)) = (first, last) else {
            out.push(json!({ "raw": part }));
            continue;
        };
        if last > first + 24 {
            out.push(json!({ "raw": part }));
            continue;
        }
        let periods: Vec<u64> = (first..=last).collect();
        let matched_end = found.get(0).map_or(0, |whole| whole.end());
        let rest = clean(part.get(matched_end..).unwrap_or(""));
        let room = rest
            .strip_prefix('(')
            .and_then(|inner| inner.strip_suffix(')'))
            .map_or(rest.clone(), str::to_string);
        for quarter in from..=to {
            out.push(json!({
                "quarter": format!("{quarter}Q"),
                "day": group(&found, 3),
                "periods": periods,
                "room": room,
            }));
        }
    }
    out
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
