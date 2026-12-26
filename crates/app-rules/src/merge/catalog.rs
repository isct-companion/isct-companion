//! A catalog offering as a course of the person's: its names, its meetings and
//! the quarters it is planned in.
use crate::error::RuleError;
use crate::schedule::course_rooms::slots;
use crate::schedule::credits::total_credits;
use crate::text::locale::{pick, ContentLanguage};
use crate::workspace::dates::Term;
use crate::workspace::periods::{clock_for_periods, TeachingPeriod};
use crate::workspace::records::{array, string};
use serde_json::{json, Value};

/// The quarters an offering is planned into when it is added in `term_id`:
/// every quarter it is taught in (3Q–4Q goes into both) of that term's year,
/// whichever quarter is on screen. One that names no quarter, or a quarter
/// that is no quarter, goes into `term_id`.
pub fn catalog_plan_terms(offering: &Value, term_id: &str) -> Vec<String> {
    let Ok(Term { year, .. }) = Term::parse(term_id) else {
        return vec![term_id.to_owned()];
    };
    let terms: Vec<_> = array(offering, "quarters")
        .iter()
        .filter_map(Value::as_str)
        .map(|taught| format!("{year}-{taught}"))
        .collect();
    if terms.is_empty() {
        vec![term_id.to_owned()]
    } else {
        terms
    }
}

/// Meetings from the LMS timetable grid, with the syllabus room of the slot
/// they overlap when known.
pub(crate) fn meetings_from_grid(
    grid: &Value,
    syllabus: &Value,
    teaching_periods: &[TeachingPeriod],
) -> Result<Value, RuleError> {
    let mut meetings = Vec::new();
    for row in grid.as_array().into_iter().flatten() {
        let day = row
            .get("day")
            .and_then(Value::as_u64)
            .ok_or_else(|| "LMS timetable slot is missing its day".to_string())?;
        let bounds = row.get("periods").and_then(Value::as_array);
        let start = bounds
            .and_then(|bounds| bounds.first())
            .and_then(Value::as_u64)
            .ok_or_else(|| "LMS timetable slot is missing its periods".to_string())?;
        let end = bounds
            .and_then(|bounds| bounds.get(1))
            .and_then(Value::as_u64)
            .unwrap_or(start);
        let period = |value: u64| {
            u8::try_from(value)
                .ok()
                .filter(|value| (1..=12).contains(value))
                .ok_or_else(|| RuleError::from("LMS timetable periods must be within 1..12"))
        };
        let (from, to) = (period(start)?, period(end)?);
        if from > to {
            return Err("LMS timetable periods are out of order".into());
        }
        let (start_time, end_time) = clock_for_periods(teaching_periods, [from, to])
            .map_err(|error| RuleError::from(error.to_string()))?;
        let twin = syllabus.as_array().into_iter().flatten().find(|meeting| {
            meeting
                .get("days")
                .and_then(Value::as_array)
                .is_some_and(|days| days.iter().any(|value| value.as_u64() == Some(day)))
                && array(meeting, "periods")
                    .iter()
                    .filter_map(Value::as_u64)
                    .any(|period| (start..=end).contains(&period))
        });
        meetings.push(json!({
            "days":[day], "periods":(from..=to).collect::<Vec<_>>(),
            "startTime":start_time, "endTime":end_time,
            "room":twin.and_then(|twin| twin.get("room")).cloned().unwrap_or_else(|| json!(""))
        }));
    }
    Ok(Value::Array(meetings))
}

/// Localized instructor names shared by the catalog description and school course projection.
pub(crate) fn catalog_instructor_names(offering: &Value) -> Value {
    let mut names = serde_json::Map::new();
    for language in ["ja", "en"] {
        let value = offering["instructors"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|name| name[language].as_str())
            .filter(|name| !name.is_empty())
            .collect::<Vec<_>>()
            .join(" / ");
        if !value.is_empty() {
            names.insert(language.into(), value.into());
        }
    }
    Value::Object(names)
}

pub fn planned_catalog_course(
    offering: &Value,
    course_id: &str,
    term_id: &str,
    language: ContentLanguage,
    teaching_periods: &[TeachingPeriod],
) -> Result<Value, RuleError> {
    let offering_id = string(offering, "id")?;
    let total = total_credits(offering);
    let instructor = offering
        .get("instructors")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|value| pick(Some(value), language))
        .collect::<Vec<_>>()
        .join(" / ");
    Ok(json!({
        "id":course_id, "kind":"course", "termId":term_id, "offeringId":offering_id,
        "names":{"title":offering.get("title"),"instructor":catalog_instructor_names(offering)},
        "code":offering.get("code").and_then(Value::as_str).unwrap_or_default(),
        "title":pick(offering.get("title"), language).unwrap_or_default(), "instructor":instructor, "credits":total,
        "creditSplit":offering["credits"],
        "instructionLanguage":normalize_language(offering.get("instructionLanguage").and_then(Value::as_str)),
        "color":"#556b8d", "meetings":catalog_meetings(offering, teaching_periods)?,
        "url":offering.get("syllabusUrl"),
        "source":{"provider":"kyomu","externalId":offering_id}
    }))
}

/// The offering's weekly slots, each with its rooms as the syllabus prints
/// them.
pub fn catalog_meetings(
    offering: &Value,
    teaching_periods: &[TeachingPeriod],
) -> Result<Value, RuleError> {
    let mut meetings = Vec::new();
    for (entry, room) in slots(offering) {
        if entry.get("kind").and_then(Value::as_str) != Some("weekly") {
            continue;
        }
        let day = &entry["day"];
        let bounds: [u8; 2] = serde_json::from_value(entry["periods"].clone())?;
        let periods: Vec<_> = (bounds[0]..=bounds[1]).collect();
        let (start_time, end_time) = clock_for_periods(teaching_periods, bounds)
            .map_err(|error| RuleError::from(error.to_string()))?;
        meetings.push(json!({"days":[day],"periods":periods,"startTime":start_time,"endTime":end_time,"room":room}));
    }
    Ok(Value::Array(meetings))
}

fn normalize_language(value: Option<&str>) -> &'static str {
    match value.unwrap_or_default().to_ascii_lowercase().as_str() {
        "ja" | "japanese" | "日本語" => "ja",
        "en" | "english" | "英語" => "en",
        "ja-en" => "ja-en",
        _ => "other",
    }
}
