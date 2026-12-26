//! Showing or copying a saved secret. Every shell reads one through
//! `Core::read_saved_secret`, which first has the operating system check
//! that the device's owner is there, so no shell can leave the check out.
//!
//! The check guards against someone else at an unlocked device. The vault
//! items themselves cannot demand it: Core signs in with them in the
//! background, with nobody there to answer.
//!
//! One passed check opens every saved secret for [`CONFIRMED_FOR`]. Locking
//! the device does not end that: unlocking it takes the same finger, face or
//! passcode.

use app_infra::{http::BoxFuture, tasks::RuntimeTaskError, vault::SecretError};
use app_jobs::cloud::credentials;
use app_rules::error::{Coded, ErrorCode};
use app_school::session::{
    auth::{SchoolAuthError, SchoolAuthProfile, SchoolAuthService},
    SchoolSessions,
};
use serde::{Deserialize, Serialize};
use std::{
    sync::{Arc, Mutex, OnceLock, PoisonError},
    time::{Duration, Instant, SystemTime},
};
use thiserror::Error;

/// How long a copied secret may stay on the system clipboard.
pub const COPIED_SECRET_SECONDS: u32 = 120;

/// How long one passed check counts, from the moment it passed: using it does
/// not extend it.
const CONFIRMED_FOR: Duration = Duration::from_secs(5 * 60);

/// A saved secret the person can show or copy. The current six-digit code is
/// none of these: it expires on its own (`Core::school_otp_code`).
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum SavedSecret {
    SciencePassword,
    TokyoTechPassword,
    /// The card's 7 rows of 10 letters, one row a line.
    Matrix,
    /// The OTP setup as it was saved: a link or a bare secret.
    OtpSetup,
    /// The OTP setup as an `otpauth://` link another authenticator opens.
    OtpLink,
    /// `OtpLink` as an SVG QR code.
    OtpQr,
    /// The password of the encrypted credential copy in the cloud.
    BackupPassword,
}

impl SavedSecret {
    fn profile(self) -> Option<SchoolAuthProfile> {
        match self {
            Self::SciencePassword | Self::OtpSetup | Self::OtpLink | Self::OtpQr => {
                Some(SchoolAuthProfile::Science)
            }
            Self::TokyoTechPassword | Self::Matrix => Some(SchoolAuthProfile::TokyoTech),
            Self::BackupPassword => None,
        }
    }
}

#[derive(Clone, Debug, Error, Eq, PartialEq)]
pub enum OwnerCheckError {
    #[error("The person cancelled the device check.")]
    Cancelled,
    /// The device has neither biometrics nor a passcode to ask for.
    #[error("The device has no screen lock to check its owner with.")]
    NoDeviceLock,
    #[error("The device check failed: {0}")]
    Failed(String),
}

impl Coded for OwnerCheckError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::Cancelled => ErrorCode::Cancelled,
            Self::NoDeviceLock => ErrorCode::DeviceLockMissing,
            Self::Failed(_) => ErrorCode::DeviceCheckFailed,
        }
    }
}

/// The operating system's own check that the device's owner is there:
/// biometrics, or the device's passcode instead.
pub trait OwnerCheck: Send + Sync {
    fn verify(&self) -> BoxFuture<'_, Result<(), OwnerCheckError>>;
}

/// When the owner was last confirmed, on both clocks: the monotonic one
/// stands still while the computer sleeps, and the wall clock can be set back.
#[derive(Clone, Copy)]
struct Confirmed {
    at: Instant,
    wall: SystemTime,
}

impl Confirmed {
    fn now() -> Self {
        Self {
            at: Instant::now(),
            wall: SystemTime::now(),
        }
    }

    fn still_counts(self, now: Self) -> bool {
        now.at.saturating_duration_since(self.at) < CONFIRMED_FOR
            && now
                .wall
                .duration_since(self.wall)
                .is_ok_and(|passed| passed < CONFIRMED_FOR)
    }
}

/// The shell's device check and its last passed answer, in memory only, so
/// quitting the app closes it.
#[derive(Default)]
pub(crate) struct OwnerGate {
    check: OnceLock<Arc<dyn OwnerCheck>>,
    /// Held while the system asks: a second prompt cancels the first.
    asking: tokio::sync::Mutex<()>,
    state: Mutex<GateState>,
}

#[derive(Default)]
struct GateState {
    confirmed: Option<Confirmed>,
    /// Counts the closings: a prompt answered after one opens nothing.
    closings: u64,
    /// Counts the prompts turned down, with why the last one was: whoever
    /// waited for it takes that answer instead of asking again.
    refusals: (u64, Option<OwnerCheckError>),
}

impl OwnerGate {
    fn state(&self) -> std::sync::MutexGuard<'_, GateState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn install(&self, check: Arc<dyn OwnerCheck>) {
        let _ = self.check.set(check);
    }

    /// Asks the system, unless a check passed within [`CONFIRMED_FOR`].
    pub(crate) async fn pass(&self) -> Result<(), OwnerCheckError> {
        let (closings, refusals) = {
            let state = self.state();
            (state.closings, state.refusals.0)
        };
        let _asking = self.asking.lock().await;
        {
            let state = self.state();
            if state.closings != closings {
                return Err(OwnerCheckError::Cancelled);
            }
            if state
                .confirmed
                .is_some_and(|confirmed| confirmed.still_counts(Confirmed::now()))
            {
                return Ok(());
            }
            if let (true, Some(refused)) = (state.refusals.0 != refusals, &state.refusals.1) {
                return Err(refused.clone());
            }
        }
        let answer = self
            .check
            .get()
            .ok_or_else(|| OwnerCheckError::Failed("no check is installed".into()))?
            .verify()
            .await;
        let mut state = self.state();
        if let Err(refused) = answer {
            state.refusals = (state.refusals.0 + 1, Some(refused.clone()));
            return Err(refused);
        }
        if state.closings != closings {
            return Err(OwnerCheckError::Cancelled);
        }
        state.confirmed = Some(Confirmed::now());
        Ok(())
    }

    /// The next secret asks again, as after an account was removed.
    pub(crate) fn close(&self) {
        let mut state = self.state();
        state.confirmed = None;
        state.closings += 1;
    }
}

#[derive(Debug, Error)]
pub enum SavedSecretError {
    #[error(transparent)]
    Check(#[from] OwnerCheckError),
    #[error(transparent)]
    School(#[from] SchoolAuthError),
    #[error(transparent)]
    Vault(#[from] SecretError),
    #[error(transparent)]
    Task(#[from] RuntimeTaskError),
    #[error("Nothing is saved to show.")]
    Missing,
}

impl Coded for SavedSecretError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::Check(error) => error.code(),
            Self::School(error) => error.code(),
            Self::Vault(error) => error.code(),
            Self::Task(error) => error.code(),
            Self::Missing => ErrorCode::InvalidInput,
        }
    }
}

/// The saved secret in plain text, once the device check passed
/// (`Core::read_saved_secret`).
pub(crate) async fn reveal(
    gate: &OwnerGate,
    secret: SavedSecret,
    auth: Arc<SchoolAuthService>,
    sessions: SchoolSessions,
) -> Result<String, SavedSecretError> {
    gate.pass().await?;
    tokio::task::spawn_blocking(move || read(secret, &auth, &sessions))
        .await
        .map_err(RuntimeTaskError::from)?
}

fn read(
    secret: SavedSecret,
    auth: &SchoolAuthService,
    sessions: &SchoolSessions,
) -> Result<String, SavedSecretError> {
    // Held until the read ends: signing out waits for it.
    let _permit = match secret.profile() {
        Some(profile) => Some(sessions.permit(profile).ok_or_else(|| {
            SchoolAuthError::SignOutIncomplete("The account is signing out.".into())
        })?),
        None => None,
    };
    let password = |profile| -> Result<String, SavedSecretError> {
        auth.load(profile)?
            .map(|credentials| credentials.password)
            .ok_or(SavedSecretError::Missing)
    };
    match secret {
        SavedSecret::SciencePassword => password(SchoolAuthProfile::Science),
        SavedSecret::TokyoTechPassword => password(SchoolAuthProfile::TokyoTech),
        SavedSecret::Matrix => Ok(auth.matrix_text()?),
        SavedSecret::OtpSetup => Ok(auth.otp_setup_text()?),
        SavedSecret::OtpLink => Ok(auth.otp_setup_link()?),
        SavedSecret::OtpQr => Ok(auth.otp_setup_qr()?),
        SavedSecret::BackupPassword => {
            credentials::saved_password(auth.vault())?.ok_or(SavedSecretError::Missing)
        }
    }
}

#[cfg(test)]
#[path = "tests/saved_secrets.rs"]
mod tests;
