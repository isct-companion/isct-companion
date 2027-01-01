//! Tools that answer what 教務 says of the person.
use super::dto::{self, all};
use super::registry::{Effect, NoArgs, Tool};
use super::timetable::Quarter;
use super::{AgentError, Context};
use app_rules::workspace::{
    contracts::GpaSummary,
    school_records::{GpaByTerm, Grade, Registration as RegistrationRecord, RequirementProgress},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub(super) struct Registration;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct RegistrationArgs {
    #[serde(default)]
    year: Option<i64>,
    #[serde(default)]
    term: Option<Quarter>,
}

#[derive(Serialize, JsonSchema)]
pub(super) struct RegistrationAnswer {
    registrations: Vec<dto::Registration>,
}

impl Tool for Registration {
    const NAME: &'static str = "registration";
    const DESCRIPTION: &'static str = "Imported read-only registration records.";
    const EFFECT: Effect = Effect::Read;
    type Args = RegistrationArgs;
    type Output = RegistrationAnswer;

    fn run(cx: &Context<'_>, args: RegistrationArgs) -> Result<RegistrationAnswer, AgentError> {
        let quarter = args.term.map(Quarter::number);
        let mut rows = cx.store.listed::<RegistrationRecord>()?;
        rows.retain(|row| {
            let year = row.offering_id.get(..4).and_then(|year| year.parse().ok());
            let mut quarters = row.quarters.iter().flatten();
            (args.year.is_none() || args.year == year)
                && quarter.is_none_or(|quarter| quarters.any(|listed| *listed == quarter))
        });
        Ok(RegistrationAnswer { registrations: all(&rows) })
    }
}

pub(super) struct Grades;

#[derive(Serialize, JsonSchema)]
pub(super) struct GradesAnswer {
    grades: Vec<dto::Grade>,
}

impl Tool for Grades {
    const NAME: &'static str = "grades";
    const DESCRIPTION: &'static str = "Imported official grade records.";
    const EFFECT: Effect = Effect::Read;
    type Args = NoArgs;
    type Output = GradesAnswer;

    fn run(cx: &Context<'_>, _: NoArgs) -> Result<GradesAnswer, AgentError> {
        Ok(GradesAnswer {
            grades: all(&cx.store.listed::<Grade>()?),
        })
    }
}

pub(super) struct Gpa;

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct GpaAnswer {
    summary: Vec<dto::GpaSummary>,
    by_term: Vec<dto::GpaTerm>,
}

impl Tool for Gpa {
    const NAME: &'static str = "gpa";
    const DESCRIPTION: &'static str = "Imported GPA, GPT and credit summaries.";
    const EFFECT: Effect = Effect::Read;
    type Args = NoArgs;
    type Output = GpaAnswer;

    fn run(cx: &Context<'_>, _: NoArgs) -> Result<GpaAnswer, AgentError> {
        Ok(GpaAnswer {
            summary: all(&cx.store.listed::<GpaSummary>()?),
            by_term: all(&cx.store.listed::<GpaByTerm>()?),
        })
    }
}

pub(super) struct Requirements;

#[derive(Serialize, JsonSchema)]
pub(super) struct RequirementsAnswer {
    requirements: Vec<dto::Requirement>,
}

impl Tool for Requirements {
    const NAME: &'static str = "requirements";
    const DESCRIPTION: &'static str = "Imported graduation requirement progress.";
    const EFFECT: Effect = Effect::Read;
    type Args = NoArgs;
    type Output = RequirementsAnswer;

    fn run(cx: &Context<'_>, _: NoArgs) -> Result<RequirementsAnswer, AgentError> {
        Ok(RequirementsAnswer {
            requirements: all(&cx.store.listed::<RequirementProgress>()?),
        })
    }
}
