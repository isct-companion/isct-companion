//! What a page reads: the schedule queries and the course finder over the
//! store's view. How an answer is computed belongs to `app_rules::views` and
//! `app_rules::finder`, and what a write changes to `workspace`.

pub(crate) mod schedule;

pub(crate) mod finder;

use app_local::store::DataError;
use app_rules::error::{Coded, ErrorCode, RuleError};
use finder::FinderError;

#[derive(Debug, thiserror::Error)]
pub enum ReadModelError {
    #[error(transparent)]
    Data(#[from] DataError),
    #[error(transparent)]
    Schedule(#[from] RuleError),
    #[error(transparent)]
    Finder(#[from] FinderError),
    #[error("{0}")]
    InvalidInput(String),
}

impl Coded for ReadModelError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::Data(error) => error.code(),
            Self::Schedule(error) => error.code(),
            Self::Finder(error) => error.code(),
            Self::InvalidInput(_) => ErrorCode::InvalidInput,
        }
    }

    fn params(&self) -> std::collections::HashMap<String, String> {
        match self {
            Self::Data(error) => error.params(),
            Self::Schedule(error) => error.params(),
            Self::Finder(error) => error.params(),
            _ => Default::default(),
        }
    }
}
