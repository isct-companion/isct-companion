//! The saved credentials out to an encrypted backup and in from one, an
//! import behind the barriers of both accounts.

use super::{slot, SchoolSessions, PROFILES};
use crate::session::auth::SchoolAuthError;

impl SchoolSessions {
    /// The verified credentials as the synchronized bundle, for an
    /// encrypted credential backup. Never crosses the WebView IPC boundary.
    pub fn export_credentials(&self) -> Result<String, SchoolAuthError> {
        self.0.auth.export_sync_payload()
    }

    /// A credential backup's payload with this device's logins put over it.
    pub fn export_credentials_over(&self, payload: &str) -> Result<String, SchoolAuthError> {
        self.0.auth.export_sync_payload_over(payload)
    }

    /// Capture before fetching the remote backup, without holding up a sign-out.
    pub fn credential_generations(&self) -> [u64; 2] {
        PROFILES.map(|profile| self.account_generation(profile))
    }

    /// Drain both captured generations in reset order before replacing the bundle.
    /// Dropping the caller does not detach the vault write from these guards.
    pub async fn import_credentials(
        &self,
        payload: String,
        generations: [u64; 2],
    ) -> Result<usize, SchoolAuthError> {
        let sessions = self.clone();
        self.0
            .tasks
            .run(async move {
                let mut closed = Vec::new();
                for profile in PROFILES {
                    let account = sessions.0.account(profile);
                    closed.push(
                        account
                            .owner
                            .close_generation(generations[slot(profile)])
                            .await
                            .ok_or_else(|| {
                                SchoolAuthError::Storage(
                                    "The account changed during backup retrieval.".into(),
                                )
                            })?,
                    );
                }
                let auth = sessions.0.auth.clone();
                let present =
                    tokio::task::spawn_blocking(move || auth.import_sync_payload(&payload))
                        .await
                        .map_err(|_| {
                            SchoolAuthError::Storage("Credential import stopped.".into())
                        })??;
                for profile in PROFILES {
                    let account = sessions.0.account(profile);
                    let saved = present.contains(&profile);
                    account.identity.set_configured(saved);
                    if !saved {
                        account.identity.forget();
                        for site in &account.sites {
                            site.forget();
                        }
                    }
                }
                drop(closed);
                sessions.0.changed();
                sessions.0.publish();
                Ok(present.len())
            })
            .await
            .map_err(|error| SchoolAuthError::Storage(error.to_string()))?
    }
}
