//! The person's weekly events on a date.
use super::contracts::{Occurrence, OccurrenceKind};
use super::times::own_clock;
use crate::error::RuleError;
use crate::workspace::colors::event_color;
use crate::workspace::dates::weekday;
use crate::workspace::records::{array, text_or_empty, visible};
use serde_json::Value;

/// Whether a weekly event takes place on `weekday`, 1 = Monday … 7 = Sunday.
pub(super) fn meets_on(event: &Value, weekday: u8) -> bool {
    array(event, "days")
        .iter()
        .any(|day| day.as_u64() == Some(u64::from(weekday)))
}

/// The weekly personal events, of the term the caller picked, that fall on `date`.
pub(crate) fn personal_occurrences(
    date: &str,
    events: &[Value],
) -> Result<Vec<Occurrence>, RuleError> {
    let day = weekday(date)?;
    Ok(events
        .iter()
        .filter(|event| visible(event) && meets_on(event, day))
        .filter_map(|event| personal_occurrence(event, date, date))
        .collect())
}

/// The block of a weekly event on `date`. None when its times cannot be read.
pub(super) fn personal_occurrence(
    event: &Value,
    date: &str,
    key: impl std::fmt::Display,
) -> Option<Occurrence> {
    let id = text_or_empty(event, "id");
    let (start_time, end_time) = own_clock(
        text_or_empty(event, "startTime"),
        text_or_empty(event, "endTime"),
    )?;
    Some(Occurrence {
        key: format!("{id}-{key}"),
        id: id.into(),
        kind: OccurrenceKind::Event,
        term_id: None,
        course_id: None,
        date: date.into(),
        title: text_or_empty(event, "title").into(),
        subtitle: None,
        room: text_or_empty(event, "room").into(),
        room_label: text_or_empty(event, "room").into(),
        room_place: None,
        start_time,
        end_time,
        end_date: None,
        color: event_color(event),
        conflict: None,
        dim: None,
        cancelled: None,
        periods: None,
        conflict_with: None,
        overridden: None,
        alternation: None,
        planned: None,
        quiz: None,
        source_changed: None,
        usual_room: None,
        grid: None,
        room_editable: None,
        mark: None,
    })
}
