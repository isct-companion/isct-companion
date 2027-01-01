//! The person's weekly events on a date.
use super::contracts::{Occurrence, OccurrenceKind};
use super::times::own_clock;
use crate::error::RuleError;
use crate::workspace::colors::event_color;
use crate::workspace::contracts::PersonalEvent;
use crate::workspace::dates::weekday;

/// The weekly personal events, of the term the caller picked, that fall on `date`.
pub(crate) fn personal_occurrences<'a>(
    date: &str,
    events: impl Iterator<Item = &'a PersonalEvent>,
) -> Result<Vec<Occurrence>, RuleError> {
    let day = weekday(date)?;
    Ok(events
        .filter(|event| event.days.contains(&day))
        .filter_map(|event| personal_occurrence(event, date, date))
        .collect())
}

/// The block of a weekly event on `date`. None when its times cannot be read.
pub(super) fn personal_occurrence(
    event: &PersonalEvent,
    date: &str,
    key: impl std::fmt::Display,
) -> Option<Occurrence> {
    let id = &event.meta.id;
    let (start_time, end_time) = own_clock(&event.start_time, &event.end_time)?;
    Some(Occurrence {
        key: format!("{id}-{key}"),
        id: id.into(),
        kind: OccurrenceKind::Event,
        date: date.into(),
        title: event.title.clone(),
        room: event.room.clone(),
        room_label: event.room.clone(),
        start_time,
        end_time,
        color: event_color(event.color.as_deref(), &event.title),
        ..Occurrence::default()
    })
}
