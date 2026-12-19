mod apply;
mod client;
mod courses;
pub(crate) mod feeds;

pub(crate) use app_rules::school::subjects::printed_codes;
pub(crate) use apply::{
    apply_class_schedules, apply_courses, apply_exam_feed, apply_important_dates, apply_reference,
    apply_subjects,
};
pub(crate) use client::{KnownCourseFiles, ReferenceFetch, SubscriptionClient};
#[cfg(test)]
pub(crate) use courses::CourseFile;
pub(crate) use courses::{CourseManifest, CourseManifestFile};
pub(crate) use feeds::{
    AcademicCalendar, ClassSchedules, Departments, ExamFeedKind, ImportantDates, PublishedExamFeed,
    SubjectRegistry,
};

use crate::data::DataError;

#[derive(Debug, thiserror::Error)]
pub(crate) enum SubscriptionError {
    #[error("{0}")]
    Validation(String),
    /// The index is sound and does not list this year's file (yet).
    #[error("{0} is not published for this year")]
    NotPublished(&'static str),
    #[error("{0}")]
    Network(String),
    #[error("{0}")]
    Storage(String),
}

impl From<String> for SubscriptionError {
    fn from(message: String) -> Self {
        Self::Validation(message)
    }
}

impl From<&str> for SubscriptionError {
    fn from(message: &str) -> Self {
        Self::Validation(message.to_string())
    }
}

impl From<DataError> for SubscriptionError {
    fn from(error: DataError) -> Self {
        Self::Storage(error.to_string())
    }
}

impl From<rusqlite::Error> for SubscriptionError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Storage(error.to_string())
    }
}

impl From<serde_json::Error> for SubscriptionError {
    fn from(error: serde_json::Error) -> Self {
        Self::Validation(error.to_string())
    }
}

impl From<reqwest::Error> for SubscriptionError {
    fn from(error: reqwest::Error) -> Self {
        Self::Network(error.to_string())
    }
}

#[cfg(test)]
#[path = "../tests/subscriptions.rs"]
pub(crate) mod tests;
