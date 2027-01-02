//! Whether a newer version of the app is out.
use crate::{json::project, types::AppUpdate, SdkError, Session};

#[uniffi::export]
impl Session {
    pub fn start_app_updates(&self) {
        let Ok(_open) = self.inner.hold_open() else {
            return;
        };
        self.inner
            .core
            .start_app_updates(self.inner.app_version.clone());
    }

    /// What the update checks know now; read on start, then follow
    /// `AppUpdate` events.
    pub fn app_update(&self) -> Result<AppUpdate, SdkError> {
        self.inner.check_open()?;
        project(self.inner.core.app_update()?)
    }

    /// "Later" on the update prompt: Core stops offering `version` for this
    /// run and says so in an `AppUpdate` event.
    pub fn set_app_update_aside(&self, version: String) -> Result<(), SdkError> {
        self.inner.check_open()?;
        Ok(self.inner.core.set_app_update_aside(version)?)
    }

    /// The person's update check: now, whatever the settings say. Its
    /// release shows where they asked, not in the prompt.
    pub async fn check_app_update(&self) -> Result<(), SdkError> {
        self.run(|inner| async move { Ok(inner.core.check_app_update().await?) })
            .await
    }
}
