//! Which credentials are saved, as Settings shows it and as a launch knows
//! it: metadata cached outside the vault, so that asking need not unlock it.

use super::{
    credentials::student_admission_year, SchoolAuthError, SchoolAuthProfile, SchoolAuthService,
    SchoolCredentials,
};
use serde::{Deserialize, Serialize};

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

impl SchoolAuthService {
    pub fn status(&self) -> Result<SchoolCredentialStatus, SchoolAuthError> {
        // Metadata only: launch/session checks must not unlock Keychain merely to draw a badge.
        if let Some(mut status) = self.cached_status() {
            let missing = self.missing.lock().map(|m| m.clone()).unwrap_or_default();
            for (profile, summary) in [
                (SchoolAuthProfile::Science, &mut status.science),
                (SchoolAuthProfile::TokyoTech, &mut status.tokyo_tech),
            ] {
                // Saved but not found: Missing for the rest of this process,
                // so sync does not sign in again at once, forever, and the
                // form asks for every entry again (nothing is kept to fall
                // back on) with the username filled in. The file keeps the
                // saved metadata: a new process reads the vault again and
                // finds an item that only looked absent.
                if summary.saved && missing.contains(&profile) {
                    *summary = CredentialSummary {
                        availability: CredentialAvailability::Missing,
                        username: std::mem::take(&mut summary.username),
                        ..CredentialSummary::default()
                    };
                } else if summary.saved
                    && summary.availability != CredentialAvailability::AccessDenied
                {
                    summary.availability = CredentialAvailability::SavedLocked;
                } else if summary.availability != CredentialAvailability::Missing
                    && summary.availability != CredentialAvailability::AccessDenied
                {
                    summary.availability = CredentialAvailability::NotConfigured;
                }
            }
            status.suggested_admission_year = student_admission_year(&status.tokyo_tech.username);
            return Ok(status);
        }
        let summary = |credentials: Option<SchoolCredentials>| match credentials {
            Some(credentials) => CredentialSummary {
                availability: CredentialAvailability::Available,
                saved: true,
                username: credentials.username,
                has_otp: !credentials.otp_secret.is_empty(),
                has_matrix: !credentials.matrix.is_empty(),
            },
            None => CredentialSummary::default(),
        };
        let science = summary(self.load(SchoolAuthProfile::Science)?);
        let science = match science {
            summary if summary.saved => summary,
            summary => self
                .enrolled_otp()?
                .map_or(summary, |(owner, _)| Self::enrollment_summary(owner)),
        };
        let mut status = SchoolCredentialStatus {
            science,
            tokyo_tech: summary(self.load(SchoolAuthProfile::TokyoTech)?),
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
        let summary = match profile {
            SchoolAuthProfile::Science => status.science,
            SchoolAuthProfile::TokyoTech => status.tokyo_tech,
        };
        summary.saved
            && !matches!(
                summary.availability,
                CredentialAvailability::NotConfigured | CredentialAvailability::Missing
            )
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
        if self.status_path.is_none() {
            return;
        }
        let Some(mut status) = self.cached_status() else {
            return;
        };
        let previous = match profile {
            SchoolAuthProfile::Science => status.science.clone(),
            SchoolAuthProfile::TokyoTech => status.tokyo_tech.clone(),
        };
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
        let summary = credentials
            .map(|c| CredentialSummary {
                availability,
                saved: true,
                username: c.username.clone(),
                has_otp: !c.otp_secret.is_empty(),
                has_matrix: !c.matrix.is_empty(),
            })
            .unwrap_or_else(|| {
                if preserve_previous {
                    CredentialSummary {
                        availability,
                        ..previous
                    }
                } else {
                    CredentialSummary {
                        availability,
                        ..CredentialSummary::default()
                    }
                }
            });
        match profile {
            SchoolAuthProfile::Science => status.science = summary,
            SchoolAuthProfile::TokyoTech => status.tokyo_tech = summary,
        }
        self.write_status(&status);
    }

    pub(super) fn write_status(&self, status: &SchoolCredentialStatus) {
        let Some(path) = &self.status_path else {
            return;
        };
        let result = (|| -> Result<(), String> {
            if let Some(parent) = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
            {
                std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
            }
            let bytes = serde_json::to_vec(&status).map_err(|error| error.to_string())?;
            app_infra::files::durable_replace(path, &bytes).map_err(|error| error.to_string())
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(path);
        }
    }
}
