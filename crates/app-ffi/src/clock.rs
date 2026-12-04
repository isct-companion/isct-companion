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

#[derive(uniffi::Enum)]
pub enum ScreenTime {
    Minute,
    Second,
    ExamSearch,
    At { millis: i64 },
}

#[derive(uniffi::Object)]
pub struct ScreenWait(app_core::plan::DeadlineWait);

#[uniffi::export]
impl ScreenWait {
    pub async fn reached(&self) -> bool {
        self.0.reached().await
    }
    pub fn cancel(&self) {
        self.0.cancel();
    }
}

#[uniffi::export]
impl Session {
    pub fn screen_wait(&self, time: ScreenTime) -> Result<Arc<ScreenWait>, SdkError> {
        use app_core::plan::ScreenDeadline;
        if *self.inner.gate.lock().map_err(|_| SdkError::Closed)? {
            return Err(SdkError::Closed);
        }
        let deadline = match time {
            ScreenTime::Minute => ScreenDeadline::Minute,
            ScreenTime::Second => ScreenDeadline::Second,
            ScreenTime::ExamSearch => ScreenDeadline::ExamSearch,
            ScreenTime::At { millis } => {
                ScreenDeadline::At(chrono::DateTime::from_timestamp_millis(millis).ok_or_else(
                    || SdkError::InvalidInput {
                        detail: "Invalid screen deadline".into(),
                    },
                )?)
            }
        };
        Ok(Arc::new(ScreenWait(self.inner.core.screen_wait(deadline))))
    }
}
