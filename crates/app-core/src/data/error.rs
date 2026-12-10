use thiserror::Error;

/// Why a weekly personal event cannot be saved. Core is the only place that
/// checks these; forms show `error.<code>` (`approach/core-decides-shells-render`).
#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
pub enum EventProblem {
    #[error("the event needs a title")]
    TitleRequired,
    #[error("the event needs at least one weekday")]
    NoWeekday,
    #[error("the event must end after it starts")]
    EndsBeforeStart,
}

#[derive(Debug, Error)]
pub enum DataError {
    #[error("Exam is no longer available.")]
    ExamUnavailable,
    #[error("{0}")]
    InvalidInput(String),
    /// A weekly event a person can fix in its form; each has its own code.
    #[error(transparent)]
    Event(#[from] EventProblem),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    Compatibility(String),
    #[error("{0}")]
    Storage(String),
    /// The data folder could not be taken or its stores read.
    #[error(transparent)]
    Open(#[from] super::StoreOpenError),
}

impl From<crate::schedule::ScheduleError> for DataError {
    fn from(error: crate::schedule::ScheduleError) -> Self {
        use crate::schedule::ScheduleError;
        match error {
            ScheduleError::ExamUnavailable => Self::ExamUnavailable,
            ScheduleError::InvalidInput(message) => Self::InvalidInput(message),
            ScheduleError::Compatibility(message) => Self::Compatibility(message),
        }
    }
}

impl DataError {
    pub(crate) fn conflict(message: impl Into<String>) -> Self {
        Self::Conflict(message.into())
    }

    pub(crate) fn compatibility(message: impl Into<String>) -> Self {
        Self::Compatibility(message.into())
    }

    pub(crate) fn storage(message: impl Into<String>) -> Self {
        Self::Storage(message.into())
    }
}

impl From<String> for DataError {
    fn from(message: String) -> Self {
        Self::InvalidInput(message)
    }
}

impl From<&str> for DataError {
    fn from(message: &str) -> Self {
        Self::InvalidInput(message.to_string())
    }
}

impl From<rusqlite::Error> for DataError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Storage(error.to_string())
    }
}

impl From<std::io::Error> for DataError {
    fn from(error: std::io::Error) -> Self {
        Self::Storage(error.to_string())
    }
}

impl From<serde_json::Error> for DataError {
    fn from(error: serde_json::Error) -> Self {
        Self::Storage(error.to_string())
    }
}
