//! An intent as a caller of the list of operations gives it. The app's forms
//! may send more than Core knows; a caller who only has the schema is told of
//! a field that is misspelt or does not exist.
use super::{
    drafts::{CalendarExceptionDraft, EventFields, IntensiveDraft},
    WorkspaceIntent,
};
use app_rules::workspace::contracts::InstructionLanguage;
use schemars::JsonSchema;
use serde::{
    de::{DeserializeOwned, Error},
    Deserialize, Deserializer,
};
use serde_json::Value;

#[derive(JsonSchema)]
pub(crate) struct GivenIntent(pub WorkspaceIntent);

impl<'de> Deserialize<'de> for GivenIntent {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let given = Value::deserialize(deserializer)?;
        let intent = WorkspaceIntent::deserialize(&given).map_err(D::Error::custom)?;
        check_draft(&intent, &given["draft"])
            .map_err(|why| D::Error::custom(format!("draft: {why}")))?;
        Ok(Self(intent))
    }
}

/// Why `given` is not of the shape the schema of the intent's draft gives.
fn check_draft(intent: &WorkspaceIntent, given: &Value) -> Result<(), String> {
    match intent {
        WorkspaceIntent::SaveCourse { .. } => check_fields::<CourseDraft>(given),
        WorkspaceIntent::SaveEvent { .. } => check_fields::<EventFields>(given),
        WorkspaceIntent::SaveCalendarException { .. } => {
            check_fields::<CalendarExceptionDraft>(given)
        }
        WorkspaceIntent::SaveIntensiveSchedule { draft, .. } => {
            // Such a day would be stored and never show.
            if draft.days.iter().any(|day| day.periods.is_none()) {
                return Err("every day needs its periods".into());
            }
            check_fields::<IntensiveDraft>(given)
        }
        _ => Ok(()),
    }
}

fn check_fields<T: DeserializeOwned>(given: &Value) -> Result<(), String> {
    let mut unknown = None;
    let read: Result<T, _> = serde_ignored::deserialize(given, |field| {
        unknown.get_or_insert_with(|| field.to_string());
    });
    read.map_err(|error| error.to_string())?;
    unknown.map_or(Ok(()), |field| Err(format!("unknown field `{field}`")))
}

/// A course of the person's own. Fields left out keep their value, or start
/// empty on a new course. A course from the school takes only `title`,
/// `instructor` and `color`, all three replaced together (one left out
/// follows the school again), and `onTimetable`.
#[allow(dead_code, reason = "read through its schema and its refusals")]
#[derive(Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
#[serde(rename_all = "camelCase")]
pub(super) struct CourseDraft {
    title: Option<String>,
    code: Option<String>,
    instructor: Option<String>,
    credits: Option<f64>,
    instruction_language: Option<InstructionLanguage>,
    /// #rrggbb.
    color: Option<String>,
    meetings: Option<Vec<MeetingDraft>>,
    url: Option<String>,
    /// Shown on the timetable; a new course is unless this is false.
    on_timetable: Option<bool>,
}

/// One weekly class time of a course.
#[allow(dead_code, reason = "read through its schema and its refusals")]
#[derive(Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
#[serde(rename_all = "camelCase")]
struct MeetingDraft {
    /// Weekdays, 1 = Monday … 7 = Sunday.
    days: Vec<u8>,
    /// The teaching periods, such as [1, 2]; empty for times outside them.
    periods: Vec<u8>,
    /// HH:MM, Japan time: when the first period starts, or the class's own.
    start_time: String,
    /// HH:MM, Japan time.
    end_time: String,
    room: String,
    /// YYYY-nQ, when it does not meet in every quarter of the course.
    term_ids: Option<Vec<String>>,
    /// The first date it meets, YYYY-MM-DD.
    valid_from: Option<String>,
    /// The last date it meets, YYYY-MM-DD.
    valid_to: Option<String>,
}
