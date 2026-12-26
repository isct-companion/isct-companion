mod apply;
mod courses;
pub mod feeds;
mod stored;

pub use apply::{
    apply_class_schedules, apply_courses, apply_exam_feed, apply_important_dates, apply_reference,
    apply_subjects,
};
pub use courses::CourseFile;
pub use courses::{CourseManifest, CourseManifestFile};
pub use feeds::{
    AcademicCalendar, ClassSchedules, Departments, ExamFeedKind, ImportantDates, PublishedExamFeed,
    SubjectRegistry,
};
pub use stored::has_stored_rows;

use crate::store::DataError;
use app_rules::error::{Coded, ErrorCode as C};

#[derive(Debug, thiserror::Error)]
pub enum SubscriptionError {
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

impl Coded for SubscriptionError {
    fn code(&self) -> C {
        match self {
            SubscriptionError::Validation(_) | SubscriptionError::NotPublished(_) => {
                C::SubscriptionInvalid
            }
            SubscriptionError::Network(_) => C::Network,
            SubscriptionError::Storage(_) => C::Storage,
        }
    }
}

#[cfg(test)]
#[path = "../../tests/jobs__public__subscriptions.rs"]
mod tests;
