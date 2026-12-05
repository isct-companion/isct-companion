//! Core's one wall clock (`app_core::clock`), for the shells' own readings.

/// How far Core's clock runs ahead of the system clock, in milliseconds: zero
/// outside the demo app, whose clock starts at the demo scene's moment. The
/// shells add it to every reading of the time they compare with Core's or
/// show.
#[uniffi::export]
pub fn clock_offset_ms() -> i64 {
    app_core::clock::offset().num_milliseconds()
}

use crate::{SdkError, Session};
use std::sync::Arc;

/// Native schedulers take milliseconds. Round up so the shell never consumes
/// a directive before its deadline; Core accounts for the demo clock too.
#[uniffi::export]
pub fn wake_delay_ms(at: String) -> Result<i64, SdkError> {
    let deadline =
        at.parse::<chrono::DateTime<chrono::Utc>>()
            .map_err(|e| SdkError::InvalidInput {
                detail: e.to_string(),
            })?;
    Ok(app_core::clock::until(deadline)
        .as_nanos()
        .div_ceil(1_000_000) as i64)
}

#[uniffi::export]
impl Session {
    pub fn subscribe_deadline(
        &self,
        deadline: crate::types::Deadline,
        foreground_only: bool,
    ) -> Result<Arc<crate::Subscription>, SdkError> {
        if *self.inner.gate.lock().map_err(|_| SdkError::Closed)? {
            return Err(SdkError::Closed);
        }
        Ok(self.inner.events.subscribe_deadline(
            &self.inner.core,
            crate::json::project_input(deadline)?,
            foreground_only,
        ))
    }
}
