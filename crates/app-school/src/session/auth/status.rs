//! Which credentials are saved, as Settings shows it and as a launch knows
//! it: metadata cached outside the vault, so that asking need not unlock it.

use super::{
    credentials::student_admission_year, SchoolAuthError, SchoolAuthProfile, SchoolAuthService,
    SchoolCredentials,
};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// The credentials' status metadata, in the folder a shell keeps it in
/// (`SchoolAuthService::with_status_cache`).
pub const STATUS_FILE: &str = "school-credential-status.json";

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SchoolCredentialStatus {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub suggested_admission_year: Option<i32>,
    pub science: CredentialSummary,
    pub tokyo_tech: CredentialSummary,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct CredentialSummary {
    /// Authoritative vault state. `saved` is retained for older clients, but
    /// new callers must render this state instead of inferring availability.
    #[serde(default)]
    pub availability: CredentialAvailability,
    pub saved: bool,
    pub username: String,
    pub has_otp: bool,
    pub has_matrix: bool,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum CredentialAvailability {
    #[default]
    NotConfigured,
    /// The metadata cache says a secret exists; the vault has not been opened
    /// in this process yet.
    SavedLocked,
    Available,
    /// Metadata referred to a secret which no longer exists in the vault.
    Missing,
    /// The OS denied or failed vault access. This is deliberately distinct
    /// from a missing secret so the UI never asks the user to overwrite it.
    AccessDenied,
}

impl SchoolCredentialStatus {
    pub(super) fn summary(&self, profile: SchoolAuthProfile) -> &CredentialSummary {
        match profile {
            SchoolAuthProfile::Science => &self.science,
            SchoolAuthProfile::TokyoTech => &self.tokyo_tech,
        }
    }

    fn summary_mut(&mut self, profile: SchoolAuthProfile) -> &mut CredentialSummary {
        match profile {
            SchoolAuthProfile::Science => &mut self.science,
            SchoolAuthProfile::TokyoTech => &mut self.tokyo_tech,
        }
    }
}

impl CredentialSummary {
    fn saved(credentials: &SchoolCredentials, availability: CredentialAvailability) -> Self {
        Self {
            availability,
            saved: true,
            username: credentials.username.clone(),
            has_otp: !credentials.otp_secret.is_empty(),
            has_matrix: !credentials.matrix.is_empty(),
        }
    }

    /// The cached summary as it stands before the vault is opened; `missing`
    /// when this process looked for the credentials and did not find them.
    fn refresh(&mut self, missing: bool) {
        use CredentialAvailability::*;
        // Saved but not found: Missing for the rest of this process,
        // so sync does not sign in again at once, forever, and the
        // form asks for every entry again (nothing is kept to fall
        // back on) with the username filled in. The file keeps the
        // saved metadata: a new process reads the vault again and
        // finds an item that only looked absent.
        if self.saved && missing {
            *self = Self {
                availability: Missing,
                username: std::mem::take(&mut self.username),
                ..Self::default()
            };
        } else if self.saved && self.availability != AccessDenied {
            self.availability = SavedLocked;
        } else if !matches!(self.availability, Missing | AccessDenied) {
            self.availability = NotConfigured;
        }
    }
}

impl SchoolAuthService {
    pub fn status(&self) -> Result<SchoolCredentialStatus, SchoolAuthError> {
        // Metadata only: launch/session checks must not unlock Keychain merely to draw a badge.
        if let Some(mut status) = self.cached_status() {
            let missing = self.missing.lock().map(|m| m.clone()).unwrap_or_default();
            for profile in [SchoolAuthProfile::Science, SchoolAuthProfile::TokyoTech] {
                let missing = missing.contains(&profile);
                status.summary_mut(profile).refresh(missing);
            }
            status.suggested_admission_year = student_admission_year(&status.tokyo_tech.username);
            return Ok(status);
        }

        let available = |credentials: SchoolCredentials| {
            CredentialSummary::saved(&credentials, CredentialAvailability::Available)
        };
        let science = match self.load(SchoolAuthProfile::Science)? {
            Some(credentials) => Some(available(credentials)),
            None => self
                .enrolled_otp()?
                .map(|otp| Self::enrollment_summary(otp.username)),
        };
        let tokyo_tech = self.load(SchoolAuthProfile::TokyoTech)?.map(available);
        let mut status = SchoolCredentialStatus {
            science: science.unwrap_or_default(),
            tokyo_tech: tokyo_tech.unwrap_or_default(),
            ..Default::default()
        };
        status.suggested_admission_year = student_admission_year(&status.tokyo_tech.username);
        self.write_status(&status);
        Ok(status)
    }

    /// Whether the profile's credentials are saved, as `status` says. Only
    /// metadata: reading it never unlocks the vault.
    pub fn configured(&self, profile: SchoolAuthProfile) -> bool {
        let Ok(status) = self.status() else {
            return false;
        };
        let summary = status.summary(profile);
        summary.saved
            && !matches!(
                summary.availability,
                CredentialAvailability::NotConfigured | CredentialAvailability::Missing
            )
    }

    /// Whether the metadata says the profile's credentials are in the vault.
    pub(super) fn expects_saved(&self, profile: SchoolAuthProfile) -> bool {
        self.cached_status()
            .is_some_and(|status| status.summary(profile).saved)
    }

    pub(super) fn cached_status(&self) -> Option<SchoolCredentialStatus> {
        let path = self.status_path.as_ref()?;
        let text = std::fs::read_to_string(path).ok()?;
        if text.len() > 4096 {
            return None;
        }
        serde_json::from_str(&text).ok()
    }

    pub(super) fn record_summary(
        &self,
        profile: SchoolAuthProfile,
        credentials: Option<&SchoolCredentials>,
        availability: CredentialAvailability,
    ) {
        let Some(mut status) = self.cached_status() else {
            return;
        };
        let previous = status.summary(profile).clone();
        // A denied or empty read keeps what was saved: only a sign-out or a
        // save replaces it (see `missing`).
        let preserve_previous = matches!(
            availability,
            CredentialAvailability::AccessDenied | CredentialAvailability::Missing
        );
        let preserve_previous = preserve_previous
            || (profile == SchoolAuthProfile::Science
                && availability == CredentialAvailability::NotConfigured
                && previous.has_otp
                && !previous.saved);
        *status.summary_mut(profile) = match credentials {
            Some(credentials) => CredentialSummary::saved(credentials, availability),
            None if preserve_previous => CredentialSummary { availability, ..previous },
            None => CredentialSummary {
                availability,
                ..CredentialSummary::default()
            },
        };
        self.write_status(&status);
    }

    pub(super) fn write_status(&self, status: &SchoolCredentialStatus) {
        let Some(path) = &self.status_path else {
            return;
        };
        if write_status_file(path, status).is_err() {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn write_status_file(path: &Path, status: &SchoolCredentialStatus) -> std::io::Result<()> {
    let folder = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    if let Some(folder) = folder {
        std::fs::create_dir_all(folder)?;
    }
    app_infra::files::durable_replace(path, &serde_json::to_vec(status)?)
}
