//! A quarter as an iCalendar file.
use crate::error::RuleError;
use crate::schedule::calendar::quarter_range;
use crate::schedule::occurrence::{Occurrence, OccurrenceKind};
use crate::schedule::school_reads::SchoolReads;
use crate::views::timetable::calendar_between;
use crate::workspace::contracts::Workspace;
use crate::workspace::dates::Term;
use chrono::{DateTime, FixedOffset, Utc};
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum CalendarExportScope {
    #[default]
    Courses,
    /// Courses and the weekly personal events of the same quarters.
    CoursesAndEvents,
}

pub(crate) fn export_quarter_ics(
    workspace: &Workspace,
    school: &SchoolReads,
    term: &str,
    scope: CalendarExportScope,
    generated_at: DateTime<FixedOffset>,
) -> Result<String, RuleError> {
    Term::parse(term)?;
    let range = quarter_range(workspace, term)?.ok_or_else(|| {
        RuleError::InvalidInput("Configure this quarter's dates before exporting it.".into())
    })?;
    export_calendar_ics(workspace, school, &range.from, &range.to, scope, generated_at)
}

pub(crate) fn export_calendar_ics(
    workspace: &Workspace,
    school: &SchoolReads,
    from: &str,
    to: &str,
    scope: CalendarExportScope,
    generated_at: DateTime<FixedOffset>,
) -> Result<String, RuleError> {
    let agendas = calendar_between(workspace, school, from, to)?;
    let mut lines = vec![
        "BEGIN:VCALENDAR".into(),
        "VERSION:2.0".into(),
        "PRODID:-//IsctCompanion//EN".into(),
        "CALSCALE:GREGORIAN".into(),
        "BEGIN:VTIMEZONE".into(),
        "TZID:Asia/Tokyo".into(),
        "BEGIN:STANDARD".into(),
        "DTSTART:19700101T000000".into(),
        "TZOFFSETFROM:+0900".into(),
        "TZOFFSETTO:+0900".into(),
        "TZNAME:JST".into(),
        "END:STANDARD".into(),
        "END:VTIMEZONE".into(),
    ];
    let stamp = generated_at
        .with_timezone(&Utc)
        .format("%Y%m%dT%H%M%SZ")
        .to_string();
    let with_events = matches!(scope, CalendarExportScope::CoursesAndEvents);
    for agenda in &agendas {
        let blocks = agenda.occurrences.iter();
        let blocks = blocks.filter(|block| {
            let exported = match block.kind {
                OccurrenceKind::Course => true,
                OccurrenceKind::Event => with_events,
                OccurrenceKind::Exam => false,
            };
            exported && block.cancelled != Some(true)
        });
        lines.extend(blocks.flat_map(|block| event_lines(block, &agenda.date, &stamp)));
    }
    lines.push("END:VCALENDAR".into());
    Ok(lines
        .into_iter()
        .map(|line| fold(&line))
        .collect::<Vec<_>>()
        .join("\r\n")
        + "\r\n")
}

fn event_lines(block: &Occurrence, date: &str, stamp: &str) -> Vec<String> {
    let time = |date: &str, clock: &str| {
        format!("TZID=Asia/Tokyo:{}T{}00", date.replace('-', ""), clock.replace(':', ""))
    };
    let end_date = block.end_date.as_deref().unwrap_or(date);
    let mut lines = vec![
        "BEGIN:VEVENT".into(),
        format!("UID:{}@isctcompanion.local", percent_encode(&block.key)),
        format!("DTSTAMP:{stamp}"),
        format!("SUMMARY:{}", escape(&block.title)),
        format!("DTSTART;{}", time(date, &block.start_time)),
        format!("DTEND;{}", time(end_date, &block.end_time)),
    ];
    if !block.room_label.is_empty() {
        lines.push(format!("LOCATION:{}", escape(&block.room_label)));
    }
    lines.push("END:VEVENT".into());
    lines
}

fn escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace("\r\n", "\\n")
        .replace('\n', "\\n")
        .replace(',', "\\,")
        .replace(';', "\\;")
}

/// Letters, digits and `-_.!~*'()` stay; every other byte is `%XX`.
pub(crate) fn percent_encode(value: &str) -> String {
    const KEEP: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'_')
        .remove(b'.')
        .remove(b'!')
        .remove(b'~')
        .remove(b'*')
        .remove(b'\'')
        .remove(b'(')
        .remove(b')');
    percent_encoding::utf8_percent_encode(value, KEEP).to_string()
}

/// Cuts a line longer than 75 bytes, as the format asks.
fn fold(line: &str) -> String {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut size = 0;
    for character in line.chars() {
        let bytes = character.len_utf8();
        if size + bytes > 75 {
            parts.push(current);
            current = " ".into();
            size = 1;
        }
        current.push(character);
        size += bytes;
    }
    parts.push(current);
    parts.join("\r\n")
}
