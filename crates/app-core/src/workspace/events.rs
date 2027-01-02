//! The person's weekly events.
use super::*;
use app_rules::workspace::colors::event_color;
use app_rules::workspace::contracts::{PersonalEvent, SyncMeta};

impl WorkspaceEdit<'_> {
    /// Saves the event editor.
    pub(super) fn save_event_form(
        &self,
        draft: EventFields,
        term_id: String,
        editing: Option<&EditedRow>,
    ) -> Result<(), DataError> {
        validate_term(&term_id)?;
        if let Some(editing) = editing {
            edited_row(&self.before.events, "events", editing)?;
        }
        self.save_event(draft.into_event(term_id), editing)?;
        Ok(())
    }

    /// Saves one weekly event and returns its id. Shared by the editor and the
    /// agent tools, so both meet one set of rules (`PersonalEvent::check`).
    pub(crate) fn save_event(
        &self,
        mut event: PersonalEvent,
        editing: Option<&EditedRow>,
    ) -> Result<String, DataError> {
        validate_term(&event.term_id)?;
        event.meta.id = id_for(&self.before.events, "events", editing)?;
        event.title = event.title.trim().to_owned();
        event.room = event.room.trim().to_owned();
        event.days.sort_unstable();
        event.days.dedup();
        if event.color.is_none() {
            event.color = Some(event_color(None, &event.title));
        }
        Ok(self.write.save(&event)?.meta.id)
    }

    pub(crate) fn delete_event(&self, id: &str) -> Result<(), DataError> {
        let event = live(&self.before.events, id).ok_or_else(|| not_found("events"))?;
        self.write
            .delete::<PersonalEvent>(id, Some(event.meta.rev))?;
        Ok(())
    }

    /// Copies the weekly events of one quarter into another, for a new quarter
    /// that keeps last quarter's fixed meetings.
    pub(super) fn copy_events(&self, from_term_id: &str, term_id: &str) -> Result<(), DataError> {
        validate_term(from_term_id)?;
        if from_term_id == term_id {
            return Err("events cannot be copied into their own quarter".into());
        }
        let events = self.before.events.iter();
        let events: Vec<_> = events
            .filter(|event| !event.is_deleted() && event.term_id == from_term_id)
            .collect();
        if events.is_empty() {
            return Err("that quarter has no weekly events".into());
        }
        for event in events {
            let mut copy = event.clone();
            copy.term_id = term_id.to_owned();
            self.save_event(copy, None)?;
        }
        Ok(())
    }
}

impl EventFields {
    fn into_event(self, term_id: String) -> PersonalEvent {
        PersonalEvent {
            // The write gives it its id and revision.
            meta: SyncMeta::default(),
            kind: "event".into(),
            term_id,
            title: self.title,
            room: self.room.unwrap_or_default(),
            days: self.days,
            start_time: self.start_time,
            end_time: self.end_time,
            color: self.color,
        }
    }
}
