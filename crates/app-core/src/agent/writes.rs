//! Tools that change the person's plan and weekly personal events, in an
//! agent's own terms: an offering or event by its id. The app's other changes
//! are tools as they are (`registry::CHANGES`). Each write runs in one
//! transaction and rechecks agent access there.
use super::reads::IdArgs;
use super::registry::{Effect, Tool};
use super::{non_empty, parse_term, AgentError, Context};
use crate::workspace::reads::{CATALOG_PLANS, EVENTS};
use crate::workspace::WorkspaceEdit;
use app_local::store::DataError;
use app_rules::workspace::{
    contracts::{PersonalEvent, PlanItem, SyncMeta, Workspace},
    dates::Term,
    records::EditedRow,
    rows::{self, Stored},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct PlanAddArgs {
    /// A catalog offering id from `search_catalog`.
    offering_id: String,
}

pub(super) struct PlanAdd;

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct PlanAdded {
    course_id: String,
    /// Every quarter the offering is planned in.
    terms: Vec<String>,
}

impl Tool for PlanAdd {
    const NAME: &'static str = "plan_add";
    const DESCRIPTION: &'static str = "Add a catalog offering from search_catalog to the person's local plan, in every quarter it is taught in (3Q–4Q goes into both).";
    const EFFECT: Effect = Effect::LocalWrite;
    const IDEMPOTENT: bool = true;
    type Args = PlanAddArgs;
    type Output = PlanAdded;

    fn run(cx: &Context<'_>, args: PlanAddArgs) -> Result<PlanAdded, AgentError> {
        let offering_id = non_empty(&args.offering_id, "offeringId")?;
        Ok(cx
            .store
            .agent_write(CATALOG_PLANS, |write, before, school| {
                let edit = WorkspaceEdit { write, before, school };
                edit.add_catalog_courses(vec![offering_id.to_owned()])?;

                let plans = write.all::<PlanItem>()?.into_iter();
                let of_offering = plans.filter(|plan| {
                    !plan.is_deleted() && plan.offering_id.as_deref() == Some(offering_id)
                });
                // Two devices can each hold a row for one placement.
                let terms: BTreeSet<_> = of_offering.map(|plan| plan.term_id).collect();
                let first = terms
                    .first()
                    .ok_or_else(|| DataError::storage("the offering was not planned"))?;
                let course_id = write.offering_course_id(Term::parse(first)?.year, offering_id)?;
                Ok(PlanAdded {
                    course_id,
                    terms: terms.into_iter().collect(),
                })
            })?)
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct PlanRemoveArgs {
    /// The offering id the plan was added with.
    offering_id: String,
    /// YYYY-nQ, the one quarter to take it out of.
    term: String,
}

pub(super) struct PlanRemove;

#[derive(Serialize, JsonSchema)]
pub(super) struct PlanRemoved {
    removed: usize,
}

impl Tool for PlanRemove {
    const NAME: &'static str = "plan_remove";
    const DESCRIPTION: &'static str = "Remove an offering from the person's local plan.";
    const EFFECT: Effect = Effect::LocalWrite;
    const DESTRUCTIVE: bool = true;
    type Args = PlanRemoveArgs;
    type Output = PlanRemoved;

    fn run(cx: &Context<'_>, args: PlanRemoveArgs) -> Result<PlanRemoved, AgentError> {
        let offering_id = non_empty(&args.offering_id, "offeringId")?;
        let term = non_empty(&args.term, "term")?;
        parse_term(term)?;
        let removed = cx.store.agent_write(&[], |write, before, school| {
            let plans = write.all::<PlanItem>()?;
            let of_term = plans.iter().filter(|plan| {
                plan.offering_id.as_deref() == Some(offering_id) && plan.term_id == term
            });
            let edit = WorkspaceEdit { write, before, school };
            let removed = edit.remove_catalog_plans(of_term)?;
            if removed == 0 {
                return Err(DataError::InvalidInput(format!(
                    "offering {offering_id} is not planned for {term}"
                )));
            }
            Ok(removed)
        })?;
        Ok(PlanRemoved { removed })
    }
}

/// The event a write touched.
#[derive(Serialize, JsonSchema)]
pub(super) struct EventWritten {
    id: String,
}

pub(super) struct WeeklyEventCreate;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct NewEvent {
    /// YYYY-nQ.
    term: String,
    title: String,
    /// Weekdays, 1 = Monday … 7 = Sunday; at least one.
    days: Vec<u8>,
    /// HH:MM, Japan time.
    start_time: String,
    /// HH:MM, Japan time.
    end_time: String,
    #[serde(default)]
    room: Option<String>,
}

impl Tool for WeeklyEventCreate {
    const NAME: &'static str = "weekly_event_create";
    const DESCRIPTION: &'static str = "Create a weekly personal event (a lab meeting, club meeting or seminar) in one quarter and return its id. term is YYYY-nQ; times are HH:MM in Japan time. One-off events belong in the person's own calendar app.";
    const EFFECT: Effect = Effect::LocalWrite;
    type Args = NewEvent;
    type Output = EventWritten;

    fn run(cx: &Context<'_>, event: NewEvent) -> Result<EventWritten, AgentError> {
        let term = non_empty(&event.term, "term")?;
        parse_term(term)?;
        let event = PersonalEvent {
            meta: SyncMeta::default(),
            kind: "event".into(),
            term_id: term.to_owned(),
            title: non_empty(&event.title, "title")?.to_owned(),
            room: event.room.unwrap_or_default(),
            days: event.days,
            start_time: non_empty(&event.start_time, "startTime")?.to_owned(),
            end_time: non_empty(&event.end_time, "endTime")?.to_owned(),
            color: None,
        };
        let id = cx.store.agent_write(EVENTS, |write, before, school| {
            WorkspaceEdit { write, before, school }.save_event(event, None)
        })?;
        Ok(EventWritten { id })
    }
}

pub(super) struct WeeklyEventUpdate;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct EventChange {
    id: String,
    #[serde(default)]
    title: Option<String>,
    /// Weekdays, 1 = Monday … 7 = Sunday; at least one.
    #[serde(default)]
    days: Option<Vec<u8>>,
    /// HH:MM, Japan time.
    #[serde(default)]
    start_time: Option<String>,
    /// HH:MM, Japan time.
    #[serde(default)]
    end_time: Option<String>,
    #[serde(default)]
    room: Option<String>,
}

impl Tool for WeeklyEventUpdate {
    const NAME: &'static str = "weekly_event_update";
    const DESCRIPTION: &'static str =
        "Update a weekly personal event; fields left out keep their value. Times are HH:MM in Japan time.";
    const EFFECT: Effect = Effect::LocalWrite;
    const DESTRUCTIVE: bool = true;
    const IDEMPOTENT: bool = true;
    type Args = EventChange;
    type Output = EventWritten;

    fn run(cx: &Context<'_>, change: EventChange) -> Result<EventWritten, AgentError> {
        let id = non_empty(&change.id, "id")?;
        cx.store.agent_write(EVENTS, |write, before, school| {
            let mut event = live_event(before, id)?.clone();
            let editing = EditedRow::current(&event.meta)?;
            let EventChange {
                id: _,
                title,
                days,
                start_time,
                end_time,
                room,
            } = &change;
            event.title = title.clone().unwrap_or(event.title);
            event.days = days.clone().unwrap_or(event.days);
            event.start_time = start_time.clone().unwrap_or(event.start_time);
            event.end_time = end_time.clone().unwrap_or(event.end_time);
            event.room = room.clone().unwrap_or(event.room);
            WorkspaceEdit { write, before, school }.save_event(event, Some(&editing))
        })?;
        Ok(EventWritten { id: id.into() })
    }
}

pub(super) struct WeeklyEventDelete;

impl Tool for WeeklyEventDelete {
    const NAME: &'static str = "weekly_event_delete";
    const DESCRIPTION: &'static str =
        "Delete a weekly personal event. A deleted event can be neither changed nor deleted again.";
    const EFFECT: Effect = Effect::LocalWrite;
    const DESTRUCTIVE: bool = true;
    type Args = IdArgs;
    type Output = EventWritten;

    fn run(cx: &Context<'_>, IdArgs { id }: IdArgs) -> Result<EventWritten, AgentError> {
        let id = non_empty(&id, "id")?;
        cx.store.agent_write(EVENTS, |write, before, school| {
            live_event(before, id)?;
            WorkspaceEdit { write, before, school }.delete_event(id)
        })?;
        Ok(EventWritten { id: id.into() })
    }
}

/// A weekly personal event that has not been deleted, in the write's own
/// snapshot.
fn live_event<'a>(workspace: &'a Workspace, id: &str) -> Result<&'a PersonalEvent, DataError> {
    rows::by_id(&workspace.events, id)
        .ok_or_else(|| DataError::InvalidInput("event was not found".into()))
}
