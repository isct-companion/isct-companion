//! The marks an account leaves on this device beside its vault items: a
//! sign-out that is not finished, and an acceptance that outdates a refusal
//! which could not be deleted.

use super::{SchoolAuthError, SchoolAuthProfile, SchoolAuthService};

impl SchoolAuthProfile {
    fn pending_key(self) -> &'static str {
        match self {
            Self::Science => "school-sign-out-science",
            Self::TokyoTech => "school-sign-out-tokyo-tech",
        }
    }

    pub(super) fn acceptance_key(self) -> &'static str {
        match self {
            Self::Science => "school-accepted-science",
            Self::TokyoTech => "school-accepted-tokyo-tech",
        }
    }
}

impl SchoolAuthService {
    pub(crate) fn sign_out_pending(&self, profile: SchoolAuthProfile) -> bool {
        self.marker(profile.pending_key()).unwrap_or_else(|error| {
            log::warn!("Cannot read local sign-out state: {error}");
            true
        })
    }

    pub(crate) fn mark_sign_out(
        &self,
        profile: SchoolAuthProfile,
        pending: bool,
    ) -> Result<(), SchoolAuthError> {
        self.set_marker(profile.pending_key(), pending)
    }

    // The desktop and mobile shells have a local metadata directory. Pathless
    // embedders keep these non-secret markers in their device-local vault.
    pub(super) fn marker(&self, key: &str) -> Result<bool, SchoolAuthError> {
        match &self.status_path {
            Some(path) => path
                .with_file_name(key)
                .try_exists()
                .map_err(|error| SchoolAuthError::storage(error.to_string())),
            None => Ok(self.vault.load(key)?.is_some()),
        }
    }

    pub(super) fn set_marker(&self, key: &str, present: bool) -> Result<(), SchoolAuthError> {
        if let Some(path) = &self.status_path {
            let path = path.with_file_name(key);
            if present {
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|error| SchoolAuthError::storage(error.to_string()))?;
                }
                return app_infra::files::durable_replace(&path, b"1").map_err(|error| {
                    SchoolAuthError::storage(app_infra::files::failure_text(&error))
                });
            }
            return match std::fs::remove_file(path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    Err(SchoolAuthError::storage(error.to_string()))
                }
                _ => Ok(()),
            };
        }
        if present {
            self.vault.store(key, "1")?;
        } else {
            self.vault.delete(key)?;
        }
        Ok(())
    }
}
