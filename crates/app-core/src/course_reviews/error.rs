//! Why a review action failed, and what the service's refusals mean.
use crate::{
    identity::{http::Failure, IdentityError},
    saved_secrets::OwnerCheckError,
};
use app_local::store::DataError;
use app_rules::error::{named, Coded, ErrorCode, RuleError};
use serde_json::Value;
use std::collections::HashMap;

#[derive(Debug, thiserror::Error)]
pub enum ReviewError {
    #[error(transparent)]
    Identity(#[from] IdentityError),
    #[error(transparent)]
    Rule(#[from] RuleError),
    #[error(transparent)]
    Data(#[from] DataError),
    #[error("No such subject or review")]
    NotFound,
    #[error("Reviews could not be read or saved on this device")]
    Storage,
    #[error("Writing reviews is suspended until {until}")]
    Suspended { until: String },
    #[error("Today's reads are used up")]
    DailyLimit,
    #[error("Today's reports are used up")]
    ReportLimit,
    #[error("The terms must be accepted before a text is sent")]
    Terms,
    #[error("The review was refused: {}", .0.name())]
    Refused(ErrorCode),
    /// "My reviews" proves authorship, so it opens behind the device check.
    #[error(transparent)]
    OwnerCheck(#[from] OwnerCheckError),
}

/// The service's word for why it did not take one draft.
pub(super) fn refusal(code: &str) -> ErrorCode {
    match code {
        "quota" => ErrorCode::ReviewsQuota,
        "unknown-subject" => ErrorCode::ReviewsUnknownSubject,
        _ => ErrorCode::InvalidInput,
    }
}

impl From<Failure> for ReviewError {
    fn from(failure: Failure) -> Self {
        let Failure::Refused { code, detail } = &failure else {
            return Self::Identity(failure.into());
        };
        match code.as_str() {
            "suspended" => {
                let until = detail.get("until").and_then(Value::as_str);
                Self::Suspended {
                    until: until.unwrap_or_default().to_owned(),
                }
            }
            "daily-limit" => Self::DailyLimit,
            "report-limit" => Self::ReportLimit,
            "invalid-request" => Self::Refused(ErrorCode::InvalidInput),
            "not-found" => Self::NotFound,
            _ => Self::Identity(failure.into()),
        }
    }
}

impl ReviewError {
    /// The service could not be reached or is not taking changes right now:
    /// what waits stays on the device.
    pub(super) fn offline(&self) -> bool {
        matches!(
            self,
            Self::Identity(
                IdentityError::Network | IdentityError::Timeout | IdentityError::Unavailable
            )
        )
    }
}

impl Coded for ReviewError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::Identity(error) => error.code(),
            Self::Rule(error) => error.code(),
            Self::Data(error) => error.code(),
            Self::NotFound => ErrorCode::Unavailable,
            Self::Storage => ErrorCode::Storage,
            Self::Suspended { .. } => ErrorCode::ReviewsSuspended,
            Self::DailyLimit => ErrorCode::ReviewsDailyLimit,
            Self::ReportLimit => ErrorCode::ReviewsReportLimit,
            Self::Terms => ErrorCode::ReviewsTerms,
            Self::Refused(code) => *code,
            Self::OwnerCheck(error) => error.code(),
        }
    }

    fn params(&self) -> HashMap<String, String> {
        match self {
            Self::Rule(error) => error.params(),
            Self::Data(error) => error.params(),
            Self::Identity(error) => error.params(),
            Self::Suspended { until } => named([("until", until.clone())]),
            _ => HashMap::new(),
        }
    }
}
