//! What the school offers: its catalog and the study guide's recommendations.
use super::{all, Credits, Text};
use app_rules::workspace::contracts;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{json, Value};

/// A course offering in the local catalog.
#[derive(Clone, Debug, Default, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub(in crate::agent) struct Offering {
    pub id: String,
    pub year: i32,
    pub(crate) quarters: Vec<String>,
    pub code: String,
    pub title: Text,
    pub(crate) instructors: Vec<Text>,
    pub(crate) instruction_language: String,
    pub(crate) credits: Credits,
    /// Weekly slots, intensive dates or registration-only rows.
    pub schedule: Value,
    pub(crate) intensive: bool,
    pub(crate) syllabus_url: String,
}

impl From<&contracts::Offering> for Offering {
    fn from(offering: &contracts::Offering) -> Self {
        let quarters = offering.quarters.iter();
        Self {
            id: offering.meta.id.clone(),
            year: offering.year,
            quarters: quarters
                .map(|quarter| quarter.as_str().to_owned())
                .collect(),
            code: offering.code.clone(),
            title: (&offering.title).into(),
            instructors: all(&offering.instructors),
            instruction_language: offering.instruction_language.as_str().to_owned(),
            credits: (&offering.credits).into(),
            schedule: json!(offering.schedule),
            intensive: offering.intensive,
            syllabus_url: offering.syllabus_url.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub(in crate::agent) struct RecommendedCourse {
    pub(crate) admission_year: i32,
    pub(crate) department_id: String,
    pub(crate) category: Text,
    pub level: i32,
    pub code: String,
    pub group: String,
    /// required or recommended.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mark: Option<String>,
    pub title: Text,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) credits: Option<Credits>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl From<&contracts::RecommendedCourse> for RecommendedCourse {
    fn from(row: &contracts::RecommendedCourse) -> Self {
        let course = &row.course;
        Self {
            admission_year: row.admission_year,
            department_id: row.department_id.clone(),
            category: (&course.category).into(),
            level: course.level,
            code: course.code.clone(),
            group: course.group.clone(),
            mark: course.mark.clone(),
            title: (&course.title).into(),
            credits: course.credits.as_ref().map(Credits::from),
            note: course.note.clone(),
        }
    }
}
