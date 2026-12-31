//! The tool that answers the school's calendar.
use super::dto::{self, all};
use super::registry::{Effect, Tool};
use super::{AgentError, Context};
use app_rules::{
    schedule::calendar::{academic_year_calendar, AcademicYearCalendar, OwnDay},
    workspace::changes::WorkspaceChange as W,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub(super) struct AcademicYear;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct YearArgs {
    /// The academic year, which starts in April.
    year: i32,
}

#[derive(Default, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct YearAnswer {
    year: i32,
    /// Whether the school's calendar for the year is stored.
    published: bool,
    quarters: Vec<YearQuarter>,
    /// Holidays, breaks, days without classes and replacement days.
    days: Vec<YearDay>,
    important_dates: Vec<dto::ImportantDate>,
}

#[derive(Default, Serialize, JsonSchema)]
#[serde(default)]
struct YearQuarter {
    quarter: String,
    from: String,
    to: String,
}

#[derive(Default, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
struct YearDay {
    date: String,
    /// no-class, holiday, break or replacement.
    #[serde(rename = "type")]
    kind: String,
    /// The weekday whose classes meet, 1 = Monday.
    #[serde(skip_serializing_if = "Option::is_none")]
    replacement_day: Option<u8>,
    label: String,
    /// The person's own change to this day, as `save_calendar_exception` and
    /// `delete_calendar_exception` take it.
    #[serde(skip_serializing_if = "Option::is_none")]
    exception: Option<Exception>,
}

#[derive(Serialize, JsonSchema)]
struct Exception {
    id: String,
    version: String,
}

impl From<AcademicYearCalendar> for YearAnswer {
    fn from(calendar: AcademicYearCalendar) -> Self {
        let quarters = calendar.quarters.into_iter().map(|quarter| YearQuarter {
            quarter: quarter.quarter,
            from: quarter.from,
            to: quarter.to,
        });
        let days = calendar.days.into_iter().map(|day| YearDay {
            date: day.date,
            kind: day.day_type,
            replacement_day: day.replacement_day,
            label: day.label,
            exception: day.exception.map(|OwnDay(own)| Exception {
                id: own.meta.id,
                version: own.meta.edit_version.unwrap_or_default(),
            }),
        });
        Self {
            year: calendar.year,
            published: calendar.published,
            quarters: quarters.collect(),
            days: days.collect(),
            important_dates: all(calendar.important_dates.iter().map(|date| &date.row)),
        }
    }
}

impl Tool for AcademicYear {
    const NAME: &'static str = "academic_year";
    const DESCRIPTION: &'static str = "An academic year's calendar with the person's changes applied: when each quarter starts and ends, holidays, breaks, days without classes, replacement days and the school's important dates.";
    const EFFECT: Effect = Effect::Read;
    const READS: &'static [W] = &[W::Calendar, W::Settings];
    type Args = YearArgs;
    type Output = YearAnswer;

    fn run(cx: &Context<'_>, YearArgs { year }: YearArgs) -> Result<YearAnswer, AgentError> {
        let (workspace, _) = cx.view()?;
        Ok(academic_year_calendar(&workspace, year)?.into())
    }
}
