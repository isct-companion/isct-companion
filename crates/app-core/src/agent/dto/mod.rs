//! What tools answer. Each type lists the fields an agent gets of a stored
//! record: sync bookkeeping, and any field the store adds later, never reaches
//! a client unless it is named here. School HTML
//! arrives as plain text.
mod catalog;
mod courses;
mod exams;
mod records;
mod schedule;

pub(super) use catalog::{Offering, RecommendedCourse};
pub(super) use courses::{Assignment, Course, Event, Intensive, LmsItem};
pub(super) use exams::Exam;
pub(super) use records::{GpaSummary, GpaTerm, Grade, Registration, Requirement};
pub(super) use schedule::{CalendarDay, Day, ImportantDate, Occurrence, ScheduleProblem};

use app_rules::{text::locale::Localized, workspace::contracts};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Each record as a tool answers it.
pub(super) fn all<'a, R: 'a, T: From<&'a R>>(records: impl IntoIterator<Item = &'a R>) -> Vec<T> {
    records.into_iter().map(T::from).collect()
}

/// Text in the school's languages.
#[derive(Clone, Debug, Default, Serialize, JsonSchema)]
#[serde(default)]
pub(super) struct Text {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ja: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) en: Option<String>,
}

impl From<&Localized> for Text {
    fn from(text: &Localized) -> Self {
        Self {
            ja: text.ja.clone(),
            en: text.en.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, JsonSchema)]
#[serde(default)]
pub(super) struct Credits {
    pub(crate) lecture: f64,
    pub(crate) exercise: f64,
    pub(crate) lab: f64,
}

impl From<&contracts::CreditSplit> for Credits {
    fn from(credits: &contracts::CreditSplit) -> Self {
        Self {
            lecture: credits.lecture,
            exercise: credits.exercise,
            lab: credits.lab,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub(super) struct FolderFile {
    pub name: String,
    pub url: String,
}

impl From<&contracts::FolderFile> for FolderFile {
    fn from(file: &contracts::FolderFile) -> Self {
        Self {
            name: file.name.clone(),
            url: file.url.clone(),
        }
    }
}

/// The name a Core enum serializes as.
pub(super) fn wire_name<T: Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(name)) => name,
        _ => String::new(),
    }
}
