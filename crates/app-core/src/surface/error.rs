//! Why something failed, as a stable code with its values and diagnostic text.
//! Each error type maps itself to a code beside its definition.

pub use app_rules::error::{Coded, CoreFailure, ErrorCode};
pub use tool_matrix::MatrixScanError;

/// A Matrix scan's failure with its code: the scanner knows no codes, as the
/// tools stand apart from Core.
#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub struct MatrixFailure(#[from] pub MatrixScanError);

impl Coded for MatrixFailure {
    fn code(&self) -> ErrorCode {
        match &self.0 {
            MatrixScanError::Ended => ErrorCode::MatrixScanEnded,
            MatrixScanError::InvalidFrame(_) => ErrorCode::InvalidInput,
            MatrixScanError::Unreadable(_) => ErrorCode::MatrixUnreadable,
            MatrixScanError::Unavailable => ErrorCode::Unavailable,
            MatrixScanError::Backend(_) => ErrorCode::Internal,
        }
    }
}

#[cfg(test)]
#[path = "../tests/error_code.rs"]
mod tests;
