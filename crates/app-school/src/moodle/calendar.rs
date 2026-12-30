//! `lms.deadlines` and `lms.history`: the LMS calendar's events that are
//! deadlines.
use super::{
    fields::{decode_fields, pick},
    links::view_url_cmid,
};
use crate::pages::SchoolParseError;
use app_rules::school::lms::{id_of, LmsDeadlines, LmsHistoryMonth};
use chrono::NaiveDate;
use serde_json::{json, Value};
use std::collections::HashSet;

const MAX_EVENTS: usize = 5_000;
pub(crate) const ACTION_EVENT_KEYS: [&str; 9] = [
    "id",
    "instance",
    "modulename",
    "name",
    "activityname",
    "timesort",
    "overdue",
    "eventtype",
    "url",
];
pub(crate) const UPCOMING_EVENT_KEYS: [&str; 7] = [
    "id",
    "instance",
    "modulename",
    "name",
    "timesort",
    "eventtype",
    "url",
];

/// The `lms.history` months: April to March of every enrolled academic
/// year, up to today, at most 48.
pub fn months_to_read(years: &[i32], today: NaiveDate) -> Vec<(i32, u32)> {
    let mut seen = HashSet::new();
    let mut months = Vec::new();
    for year in years.iter().copied().filter(|year| seen.insert(*year)) {
        for index in 0..12u32 {
            if months.len() >= 48 {
                return months;
            }
            let (y, m) = if index < 9 {
                (year, 4 + index)
            } else {
                (year + 1, index - 8)
            };
            if NaiveDate::from_ymd_opt(y, m, 1).is_some_and(|first| first <= today) {
                months.push((y, m));
            }
        }
    }
    months
}

/// One calendar event in the stored shape. Ingest keys work by cmid; the
/// activity link names it, so it is used whenever present. (The calendar
/// exporter fills `instance` with the cmid as well; the link makes that
/// independent of the exporter.)
pub(crate) fn normalize_event(event: &Value, keys: &[&str]) -> Value {
    let mut out = pick(event, keys);
    if let Some(cmid) = event
        .get("url")
        .and_then(Value::as_str)
        .and_then(view_url_cmid)
    {
        out["instance"] = json!(cmid);
    }
    if out.get("timesort").is_none() {
        if let Some(time) = event.get("timesort").or_else(|| event.get("timestart")) {
            out["timesort"] = time.clone();
        }
    }
    out["course"] = json!({"id": event.get("course").and_then(|course| course.get("id"))});
    out
}

/// Assignment and quiz deadlines from a monthly calendar view.
pub(crate) fn month_deadlines(view: &Value) -> Vec<Value> {
    let list = |value: Option<&Value>, key: &str| {
        value
            .and_then(|value| value.get(key))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let mut out = Vec::new();
    for week in list(Some(view), "weeks") {
        for day in list(Some(&week), "days") {
            for event in list(Some(&day), "events") {
                let module = event.get("modulename").and_then(Value::as_str);
                let kind = event.get("eventtype").and_then(Value::as_str);
                if matches!(module, Some("assign" | "quiz"))
                    && matches!(kind, Some("due" | "close"))
                {
                    out.push(normalize_event(
                        &event,
                        &["id", "instance", "modulename", "name", "eventtype", "url"],
                    ));
                }
            }
        }
    }
    out
}

/// The trust boundary of `lms.deadlines`.
pub(crate) fn validate_deadlines(raw: LmsDeadlines) -> Result<LmsDeadlines, SchoolParseError> {
    if raw.action_events.len() > MAX_EVENTS || raw.dated_events.len() > MAX_EVENTS {
        return Err("LMS deadlines exceed the event limit".into());
    }
    Ok(LmsDeadlines {
        action_events: deadline_events(raw.action_events),
        dated_events: deadline_events(raw.dated_events),
    })
}

/// The trust boundary of `lms.history`: `month` is `YYYY-MM`.
pub(crate) fn validate_history(
    month: &str,
    events: Vec<Value>,
) -> Result<LmsHistoryMonth, SchoolParseError> {
    let valid = month.len() == 7
        && month.as_bytes()[4] == b'-'
        && month
            .bytes()
            .enumerate()
            .all(|(index, byte)| index == 4 || byte.is_ascii_digit());
    if !valid {
        return Err("LMS history month is malformed".into());
    }
    if events.len() > MAX_EVENTS {
        return Err("LMS history exceeds the event limit".into());
    }
    Ok(LmsHistoryMonth {
        month: month.to_string(),
        events: deadline_events(events),
    })
}

fn valid_event(event: &Value) -> bool {
    id_of(event.get("instance")).is_some()
        && id_of(event.get("course").and_then(|course| course.get("id"))).is_some()
        && event.get("timesort").and_then(Value::as_i64).is_some()
}

/// Calendar entries without an activity, a course or a time are site and
/// personal events, not deadlines: they are dropped, not a failure.
fn deadline_events(list: Vec<Value>) -> Vec<Value> {
    list.into_iter()
        .filter(valid_event)
        .map(|mut event| {
            decode_fields(&mut event, &["name", "activityname"]);
            event
        })
        .collect()
}

#[cfg(test)]
#[path = "../tests/school__moodle__calendar.rs"]
mod tests;
