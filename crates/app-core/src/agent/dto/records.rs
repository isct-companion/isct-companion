//! What 教務 says of the person: grades, credits and registrations.
use super::{Credits, Text};
use app_rules::workspace::{contracts, school_records};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{json, Value};

#[derive(Clone, Debug, Default, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub(in crate::agent) struct GpaSummary {
    pub scope: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) gpa: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) gpt: Option<f64>,
    pub(crate) earned_credits: f64,
}

impl From<&contracts::GpaSummary> for GpaSummary {
    fn from(summary: &contracts::GpaSummary) -> Self {
        Self {
            scope: summary.scope.clone(),
            gpa: summary.gpa,
            gpt: summary.gpt,
            earned_credits: summary.earned_credits,
        }
    }
}

/// One row of the 教務 GPA-by-term table, cell by cell.
#[derive(Clone, Debug, Default, Serialize, JsonSchema)]
#[serde(default)]
pub(in crate::agent) struct GpaTerm {
    pub cells: Value,
}

impl From<&school_records::GpaByTerm> for GpaTerm {
    fn from(row: &school_records::GpaByTerm) -> Self {
        Self { cells: json!(row.cells) }
    }
}

/// One cell of the 教務 graduation requirement tables.
#[derive(Clone, Debug, Default, Serialize, JsonSchema)]
#[serde(default)]
pub(in crate::agent) struct Requirement {
    pub(crate) table: u32,
    pub(crate) category: String,
    pub label: String,
    pub value: Value,
}

impl From<&school_records::RequirementProgress> for Requirement {
    fn from(cell: &school_records::RequirementProgress) -> Self {
        Self {
            table: cell.table,
            category: cell.category.clone(),
            label: cell.label.clone(),
            value: cell.value.as_str().into(),
        }
    }
}

/// One 教務 grade row; undergraduate and graduate pages fill different
/// fields.
#[derive(Clone, Debug, Default, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub(in crate::agent) struct Grade {
    pub(crate) category: Text,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) instructor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) recommended: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) credits: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) effective_credits: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quarter: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed: Option<String>,
}

impl From<&school_records::Grade> for Grade {
    fn from(grade: &school_records::Grade) -> Self {
        Self {
            category: (&grade.category).into(),
            title: grade.title.clone(),
            code: grade.code.clone(),
            instructor: grade.instructor.clone(),
            recommended: grade.recommended.clone(),
            credits: grade.credits.clone(),
            effective_credits: grade.effective_credits,
            result: grade.result.clone(),
            quarter: grade.quarter.clone(),
            completed: grade.completed.clone(),
        }
    }
}

/// One 教務 registration or declared-credit row.
#[derive(Clone, Debug, Default, Serialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub(in crate::agent) struct Registration {
    pub(crate) offering_id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) instructor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub term_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) quarters: Option<Vec<u8>>,
    /// Quarter, weekday and periods as the page lists them.
    #[serde(skip_serializing_if = "Value::is_null")]
    pub schedule: Value,
    /// Requirement category and mark (required, recommended, elective).
    #[serde(skip_serializing_if = "Value::is_null")]
    pub requirement: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) course_state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) declared_only: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) credits: Option<Credits>,
    #[serde(skip_serializing_if = "Value::is_null")]
    pub(crate) unit: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) unit_total: Option<f64>,
}

impl From<&school_records::Registration> for Registration {
    fn from(row: &school_records::Registration) -> Self {
        Self {
            offering_id: row.offering_id.clone(),
            title: row.title.clone().unwrap_or_default(),
            code: row.code.clone(),
            instructor: row.instructor.clone(),
            // Its page names the quarters alone.
            term_id: None,
            quarters: row.quarters.clone(),
            schedule: json!(row.schedule),
            requirement: json!(row.requirement),
            course_state: row.course_state.clone(),
            declared_only: row.declared_only,
            credits: row.credits.as_ref().map(Credits::from),
            unit: json!(row.unit),
            unit_total: row.unit_total,
        }
    }
}
