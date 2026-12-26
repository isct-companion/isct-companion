//! The saved secrets the person can show or copy, behind the device check.
use super::Core;
use crate::saved_secrets::{self, OwnerCheck, SavedSecret, SavedSecretError};
use std::sync::Arc;

impl Core {
    /// Installs the shell's device check, once. Without it every saved
    /// secret stays closed.
    pub fn attach_owner_check(&self, check: Arc<dyn OwnerCheck>) {
        self.owner_gate.install(check);
    }

    /// The person put the app away while it keeps running (the desktop's
    /// closed window): the next saved secret asks for the check again.
    pub fn lock_saved_secrets(&self) {
        self.owner_gate.close();
    }

    /// The saved secret in plain text, behind the device check. It is read
    /// only once that passed, so a sign-out meanwhile leaves nothing to show.
    pub async fn read_saved_secret(&self, secret: SavedSecret) -> Result<String, SavedSecretError> {
        if matches!(secret, SavedSecret::IdentityPhrase | SavedSecret::IdentityQr) {
            self.owner_gate.pass().await?;
            let identity = &self.anonymous()?.identity;
            return Ok(match secret {
                SavedSecret::IdentityQr => identity.phrase_qr()?,
                _ => identity.phrase()?,
            });
        }
        saved_secrets::reveal(&self.owner_gate, secret, self.auth.clone(), self.sessions.clone())
            .await
    }
}
