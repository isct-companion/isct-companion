//! `lms.deadlines` and `lms.history`: the LMS calendar's events that are
//! deadlines.
use super::{
    error::required_list,
    fields::{id, list, text},
    links::view_url_cmid,
    KeyError, MoodleFunction,
};
use crate::pages::SchoolParseError;
use app_rules::school::lms::{decode_entities, LmsHistoryMonth};
use chrono::NaiveDate;
use serde_json::{json, Value};
use std::collections::HashSet;

/// The most events one answer or one key may list.
pub(super) const MAX_EVENTS: usize = 5_000;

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

/// One deadline of the calendar as the app keeps it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DeadlineEvent {
    /// The activity's cmid.
    activity: u64,
    course: u64,
    /// Unix seconds.
    time: i64,
    /// The activity's type (`assign`, `quiz`).
    module: String,
    /// What happens then (`due`, `close`).
    kind: String,
    name: String,
    /// The activity's own name, which an open-work event carries apart from
    /// the event's.
    activity_name: Option<String>,
    url: String,
}

impl DeadlineEvent {
    /// Calendar entries without an activity, a course or a time are site and
    /// personal events, not deadlines: they are dropped, not a failure.
    pub(crate) fn parse(event: &Value) -> Option<Self> {
        let string = |key: &str| text(event, key).unwrap_or_default().to_owned();
        let url = string("url");
        Some(Self {
            // Ingest keys work by cmid; the activity link names it, so it is
            // used whenever present. (The calendar exporter fills `instance`
            // with the cmid as well; the link makes that independent of the
            // exporter.)
            activity: view_url_cmid(&url).or_else(|| id(event, "instance"))?,
            course: id(event.get("course")?, "id")?,
            time: event
                .get("timesort")
                .or_else(|| event.get("timestart"))?
                .as_i64()?,
            module: string("modulename"),
            kind: string("eventtype"),
            name: decode_entities(&string("name")),
            activity_name: event
                .get("activityname")
                .map(|_| decode_entities(&string("activityname"))),
            url,
        })
    }

    /// The record `LmsDeadlines` and `LmsHistoryMonth` hold.
    pub(crate) fn into_record(self) -> Value {
        let mut record = json!({
            "instance": self.activity,
            "course": {"id": self.course},
            "timesort": self.time,
            "modulename": self.module,
            "eventtype": self.kind,
            "name": self.name,
            "url": self.url,
        });
        if let Some(name) = self.activity_name {
            record["activityname"] = name.into();
        }
        record
    }
}

/// One page of the open-work list.
pub(super) struct ActionEventPage {
    pub(super) events: Vec<DeadlineEvent>,
    /// How many entries it lists, those that are no deadlines included.
    pub(super) listed: usize,
    /// The entry the next page starts after.
    pub(super) last: Option<i64>,
}

impl ActionEventPage {
    pub(super) fn parse(answer: &Value, function: MoodleFunction) -> Result<Self, KeyError> {
        let listed = required_list(answer, "events", function)?;
        let entry_id = |entry: &Value, key: &str| entry.get(key).and_then(Value::as_i64);
        Ok(Self {
            events: listed.iter().filter_map(DeadlineEvent::parse).collect(),
            listed: listed.len(),
            last: entry_id(answer, "lastid")
                .or_else(|| listed.last().and_then(|entry| entry_id(entry, "id"))),
        })
    }
}

/// `lms.history` from a monthly calendar view: `month` (`YYYY-MM`) and its
/// assignment and quiz deadlines.
pub(super) fn history_of_month(
    month: String,
    view: &Value,
) -> Result<LmsHistoryMonth, SchoolParseError> {
    let deadlines: Vec<&Value> = list(view, "weeks")
        .iter()
        .flat_map(|week| list(week, "days"))
        .flat_map(|day| list(day, "events"))
        .filter(|event| matches!(text(event, "modulename"), Some("assign" | "quiz")))
        .filter(|event| matches!(text(event, "eventtype"), Some("due" | "close")))
        .collect();
    if deadlines.len() > MAX_EVENTS {
        return Err("LMS history exceeds the event limit".into());
    }

    Ok(LmsHistoryMonth {
        month,
        events: deadlines
            .into_iter()
            .filter_map(DeadlineEvent::parse)
            .map(DeadlineEvent::into_record)
            .collect(),
    })
}

#[cfg(test)]
#[path = "../tests/school__moodle__calendar.rs"]
mod tests;
