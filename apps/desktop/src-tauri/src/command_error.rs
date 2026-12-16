//! What a native command rejects with: one `CoreFailure`, whether Core or
//! the desktop shell raised it. The frontend shows the copy of its code from
//! the shared locale catalogs; the cause goes to the log here, where it
//! leaves native code, and nowhere else.
use app_core::error_code::{Coded, CoreFailure, ErrorCode};
use serde::Serialize;

#[derive(Debug, Serialize)]
#[serde(transparent)]
pub(crate) struct CommandError(CoreFailure);

impl CommandError {
    /// A failure of the desktop shell itself; `detail` is for the log only.
    pub(crate) fn new(code: ErrorCode, detail: impl std::fmt::Display) -> Self {
        Self(CoreFailure::new(code, detail.to_string()).logged())
    }

    /// What the update status keeps to show.
    #[cfg(not(feature = "demo"))]
    pub(crate) fn failure(&self) -> &CoreFailure {
        &self.0
    }

    /// A blocking task that panicked or was dropped with its runtime.
    pub(crate) fn join(error: impl std::fmt::Display) -> Self {
        Self::new(ErrorCode::Internal, error)
    }
}

/// `map_err(failed(code))` for a system call's own error.
pub(crate) fn failed<E: std::fmt::Display>(code: ErrorCode) -> impl Fn(E) -> CommandError {
    move |error| CommandError::new(code, error)
}

impl<E: Coded> From<E> for CommandError {
    fn from(error: E) -> Self {
        Self(CoreFailure::report(&error))
    }
}

impl std::error::Error for CommandError {}

impl std::fmt::Display for CommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}
