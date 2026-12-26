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
        term_id: None,
        course_id: None,
        date: date.into(),
        title: event.title.clone(),
        subtitle: None,
        room: event.room.clone(),
        room_label: event.room.clone(),
        note: None,
        room_place: None,
        start_time,
        end_time,
        end_date: None,
        color: event_color(event.color.as_deref(), &event.title),
        conflict: None,
        dim: None,
        cancelled: None,
        periods: None,
        conflict_with: None,
        overridden: None,
        alternation: None,
        planned: None,
        candidate: None,
        attending: None,
        quiz: None,
        source_changed: None,
        usual_room: None,
        grid: None,
        room_editable: None,
        mark: None,
    })
}
