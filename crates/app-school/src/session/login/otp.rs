//! Which one-time password goes out: never one the school has seen, nor one
//! about to end.
use super::super::OTP_MARGIN;
use crate::session::auth::{upcoming_otps, OtpWindow, SchoolAuthError};
use std::time::{SystemTime, UNIX_EPOCH};

/// The code to send now: never one of a window with less than `OTP_MARGIN`
/// left (Extic's clock runs a little ahead), nor of `used`, the last window
/// whose code went out, or an earlier one; waits for the next window then.
pub(crate) async fn fresh_otp(
    secret: &str,
    used: Option<u64>,
) -> Result<(OtpWindow, u64), SchoolAuthError> {
    let now = unix_now();
    let (window, period) = pick_window(upcoming_otps(secret)?, now, used)
        .ok_or_else(|| SchoolAuthError::Storage("No usable one-time password window.".into()))?;
    if window.from > now {
        let wait = window.from - now + 1;
        log::info!(target: "app_school::session", "waiting {wait}s for a fresh one-time password window");
        tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
    }
    Ok((window, period))
}

/// The first of `windows` after `used` with at least `OTP_MARGIN` left at
/// `now`, and the windows' length.
pub(super) fn pick_window(
    windows: Vec<OtpWindow>,
    now: u64,
    used: Option<u64>,
) -> Option<(OtpWindow, u64)> {
    let period = match windows.as_slice() {
        [first, second, ..] => second.from.saturating_sub(first.from),
        _ => 30,
    };
    windows
        .into_iter()
        .find(|window| {
            window.from + period >= now + OTP_MARGIN.as_secs()
                && used.is_none_or(|used| window.from > used)
        })
        .map(|window| (window, period))
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or_default()
}
