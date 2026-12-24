//! Tools that change the person's plan and weekly personal events, in an
//! agent's own terms: an offering or event by its id. The app's other changes
//! are tools as they are (`registry::CHANGES`). Each write runs in one
//! transaction and rechecks agent access there.
use super::reads::IdArgs;
use super::registry::{Level, Tool};
use super::{non_empty, parse_term, text, visible_rows, AgentError, Context};
use app_local::store::DataError;
use app_rules::workspace::{dates::Term, records::string};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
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
    const LEVEL: Level = Level::Local;
    const IDEMPOTENT: bool = true;
    type Args = PlanAddArgs;
    type Output = PlanAdded;

    fn run(cx: &Context<'_>, args: PlanAddArgs) -> Result<PlanAdded, AgentError> {
        let offering_id = non_empty(&args.offering_id, "offeringId")?;
        Ok(cx.core.store.agent_write(
            crate::workspace::reads::CATALOG_PLANS,
            |write, latest_workspace| {
                crate::workspace::add_catalog_courses(
                    write,
                    latest_workspace,
                    vec![offering_id.to_owned()],
                )?;
                let plans = write.rows("plan_items")?;
                // Two devices can each hold a row for one placement.
                let terms: BTreeSet<_> = plans
                    .iter()
                    .filter(|row| row["deletedAt"].is_null() && row["offeringId"] == offering_id)
                    .map(|row| string(row, "termId"))
                    .collect::<Result<_, _>>()?;
                let first = terms
                    .first()
                    .ok_or_else(|| DataError::storage("the offering was not planned"))?;
                let course_id = write.offering_course_id(Term::parse(first)?.year, offering_id)?;
                let terms = terms.into_iter().map(str::to_owned).collect();
                Ok(PlanAdded { course_id, terms })
            },
        )?)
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
    const LEVEL: Level = Level::Local;
    const DESTRUCTIVE: bool = true;
    type Args = PlanRemoveArgs;
    type Output = PlanRemoved;

    fn run(cx: &Context<'_>, args: PlanRemoveArgs) -> Result<PlanRemoved, AgentError> {
        let offering_id = non_empty(&args.offering_id, "offeringId")?;
        let term = non_empty(&args.term, "term")?;
        parse_term(term)?;
        let removed = cx.core.store.agent_write(&[], |write, _| {
            let plans = write.rows("plan_items")?;
            let removed = crate::workspace::remove_catalog_plans(
                write,
                plans
                    .iter()
                    .filter(|row| row["offeringId"] == offering_id && row["termId"] == term),
            )?;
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
    const LEVEL: Level = Level::Local;
    type Args = NewEvent;
    type Output = EventWritten;

    fn run(cx: &Context<'_>, event: NewEvent) -> Result<EventWritten, AgentError> {
        let term = non_empty(&event.term, "term")?;
        parse_term(term)?;
        let draft = json!({
            "title": non_empty(&event.title, "title")?,
            "days": event.days,
            "startTime": non_empty(&event.start_time, "startTime")?,
            "endTime": non_empty(&event.end_time, "endTime")?,
            "room": event.room,
        });
        let id = cx
            .core
            .store
            .agent_write(crate::workspace::reads::EVENTS, |write, current| {
                crate::workspace::save_event(write, current, &draft, term, None)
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
    const LEVEL: Level = Level::Local;
    const DESTRUCTIVE: bool = true;
    const IDEMPOTENT: bool = true;
    type Args = EventChange;
    type Output = EventWritten;

    fn run(cx: &Context<'_>, change: EventChange) -> Result<EventWritten, AgentError> {
        let id = non_empty(&change.id, "id")?;
        cx.core
            .store
            .agent_write(crate::workspace::reads::EVENTS, |write, current| {
                let mut row = live_event(current, id)?;
                let editing = app_rules::workspace::records::EditedRow::current(&row)?;
                let fields = [
                    ("title", change.title.clone().map(Value::from)),
                    ("days", change.days.clone().map(Value::from)),
                    ("startTime", change.start_time.clone().map(Value::from)),
                    ("endTime", change.end_time.clone().map(Value::from)),
                    ("room", change.room.clone().map(Value::from)),
                ];
                for (key, value) in fields {
                    if let Some(value) = value {
                        row[key] = value;
                    }
                }
                let term = text(&row, "termId").unwrap_or_default().to_string();
                crate::workspace::save_event(write, current, &row, &term, Some(editing))
            })?;
        Ok(EventWritten { id: id.into() })
    }
}

pub(super) struct WeeklyEventDelete;

impl Tool for WeeklyEventDelete {
    const NAME: &'static str = "weekly_event_delete";
    const DESCRIPTION: &'static str =
        "Delete a weekly personal event. A deleted event can be neither changed nor deleted again.";
    const LEVEL: Level = Level::Local;
    const DESTRUCTIVE: bool = true;
    type Args = IdArgs;
    type Output = EventWritten;

    fn run(cx: &Context<'_>, IdArgs { id }: IdArgs) -> Result<EventWritten, AgentError> {
        let id = non_empty(&id, "id")?;
        cx.core
            .store
            .agent_write(crate::workspace::reads::EVENTS, |write, current| {
                live_event(current, id)?;
                crate::workspace::delete_event(write, current, id)
            })?;
        Ok(EventWritten { id: id.into() })
    }
}

/// A weekly personal event that has not been deleted, in the write's own
/// snapshot.
fn live_event(workspace: &Value, id: &str) -> Result<Value, DataError> {
    visible_rows(workspace, "events")
        .into_iter()
        .find(|row| text(row, "id") == Some(id))
        .ok_or_else(|| DataError::InvalidInput("event was not found".into()))
}
