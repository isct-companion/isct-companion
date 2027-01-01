//! What 教務Web's pages give as records, and (`pages`) which pages those are.
//! Reading a page into them is `app_school`'s.
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};

mod pages;
pub use pages::{expected_kind, page, page_url, Page, HOST, KYOMU_SEARCH_PATH, PAGES, STUDENT_TOP};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KyomuPayload {
    pub status: String,
    pub source_url: String,
    pub kind: String,
    #[serde(default)]
    pub data: Value,
    #[serde(default)]
    pub message: String,
}

pub fn supported_kyomu_kind(kind: &str) -> bool {
    page_url(kind).is_some()
}

fn number(raw: &str) -> Option<f64> {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    cleaned.parse().ok()
}

/// `table.tblGPASummary.mediaPC` under 通算: row 1 names the groups
/// (全ての科目 / 教養科目群 / 専門科目群), row 2 the columns (GPA, GPT,
/// 修得済単位, 合格率%), row 3 the values in the same order.
pub fn gpa_summaries(data: &Value, now: DateTime<Utc>) -> Vec<Value> {
    let Some(table) = data
        .get("overall")
        .and_then(Value::as_array)
        .and_then(|tables| tables.first())
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let row = |index: usize| -> Vec<String> {
        table
            .get(index)
            .and_then(Value::as_array)
            .map(|cells| {
                cells
                    .iter()
                    .map(|cell| cell.as_str().unwrap_or("").replace(' ', ""))
                    .collect()
            })
            .unwrap_or_default()
    };
    let (labels, values) = (row(1), row(2));
    if labels.len() != values.len() {
        return Vec::new();
    }
    // Every group starts with its GPA column.
    let mut groups: Vec<Vec<(String, String)>> = Vec::new();
    for column in labels.into_iter().zip(values) {
        if column.0.eq_ignore_ascii_case("GPA") {
            groups.push(Vec::new());
        }
        if let Some(group) = groups.last_mut() {
            group.push(column);
        }
    }
    let scopes = ["all", "liberal-arts", "major"].into_iter();
    scopes
        .zip(groups)
        .map(|(scope, columns)| gpa_summary(scope, &columns, now))
        .collect()
}

fn gpa_summary(scope: &str, columns: &[(String, String)], now: DateTime<Utc>) -> Value {
    let mut summary = json!({
        "id": format!("kyomu-gpa:{scope}"),
        "scope": scope,
        "earnedCredits": 0,
        "fetchedAt": now.to_rfc3339(),
    });
    for (label, value) in columns {
        let field = match label {
            label if label.eq_ignore_ascii_case("GPA") => "gpa",
            label if label.eq_ignore_ascii_case("GPT") => "gpt",
            label if label.contains("単位") => "earnedCredits",
            label if label.contains("合格率") => "passRate",
            _ => continue,
        };
        if let Some(number) = number(value) {
            summary[field] = number.into();
        }
    }
    summary
}

/// One row per declared course with the credits 教務Web counts: the row's
/// split, scaled so each category adds up to the total the page states.
pub fn declared_credits(data: &Value) -> Vec<Value> {
    let courses = data
        .get("courses")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let raw = |course: &Value| {
        ["lecture", "exercise", "lab"]
            .iter()
            .filter_map(|key| {
                course
                    .pointer(&format!("/credits/{key}"))
                    .and_then(Value::as_f64)
            })
            .sum::<f64>()
    };
    let mut unit_sums: HashMap<String, f64> = HashMap::new();
    for course in &courses {
        let unit = course
            .get("unit")
            .and_then(Value::as_str)
            .unwrap_or_default();
        *unit_sums.entry(unit.to_string()).or_default() += raw(course);
    }
    courses
        .iter()
        .filter_map(|course| {
            let offering = course.get("offeringId")?.as_str()?;
            let unit = course
                .get("unit")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let listed = raw(course);
            let sum = unit_sums.get(unit).copied().unwrap_or(0.0);
            let effective = match course.get("unitTotal").and_then(Value::as_f64) {
                Some(total) if sum > 0.0 => listed * total / sum,
                _ => listed,
            };
            let mut row = course.clone();
            let object = row.as_object_mut()?;
            object.insert("id".into(), format!("kyomu-declared:{offering}").into());
            object.insert("kind".into(), "declared".into());
            // Two decimals: halves and quarters stay exact, float noise does not.
            object.insert("effectiveCredits".into(), ((effective * 100.0).round() / 100.0).into());
            Some(row)
        })
        .collect()
}

/// What a complete registered-courses page covers: the academic year its
/// courses belong to and the quarters it lists. Only such a page, read in
/// the same operation, may say a declared course is gone (`d/h8nbng`).
#[derive(Clone, Debug, PartialEq)]
pub struct RegistrationScope {
    pub year: i32,
    pub quarters: Vec<Value>,
}

/// The scope a complete registered-courses page proves (`d/sgfx8a`): its
/// quarters, and the one academic year every listed course belongs to (the
/// first four digits of an official offering id). `None` for an unavailable
/// or other page, one listing no quarters, and one whose year the page does
/// not prove: no course to tell it, or courses of two years (a rollover).
/// The page's row order never matters, and the device's date is no evidence.
pub fn registration_scope(payload: &KyomuPayload) -> Option<RegistrationScope> {
    if payload.status != "ok" || payload.kind != "registrations" {
        return None;
    }
    let years: BTreeSet<i32> = payload.data["courses"]
        .as_array()?
        .iter()
        .map(|course| {
            course["offeringId"]
                .as_str()
                .and_then(|id| id.get(..4))
                .and_then(|year| year.parse::<i32>().ok())
        })
        .collect::<Option<_>>()?;
    let year = match years.len() {
        1 => years.into_iter().next()?,
        _ => return None,
    };
    let quarters = payload.data["quarters"].as_array()?.clone();
    (!quarters.is_empty()).then_some(RegistrationScope { year, quarters })
}

/// The array under `key`; empty where there is none.
fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    let items = value.get(key).and_then(Value::as_array);
    items.map_or(&[], Vec::as_slice)
}

/// One requirement per cell, identified by its row label and category.
pub fn requirements(data: &Value) -> Vec<(String, Value)> {
    let mut records = Vec::new();
    for (index, table) in list(data, "tables").iter().enumerate() {
        let headers = list(table, "headers");
        for row in list(table, "rows") {
            let label = row.get("label").and_then(Value::as_str).unwrap_or("");
            for (column, value) in list(row, "values").iter().enumerate() {
                let category = headers.get(column + 1).and_then(Value::as_str);
                let category = category.unwrap_or("");
                let id = format!("kyomu-requirement:{index}:{column}:{category}:{label}");
                let record = json!({"id": id, "table": index, "category": category, "label": label, "value": value});
                records.push((id, record));
            }
        }
    }
    records
}
