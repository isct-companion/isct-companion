//! The school accounts: what is saved, signing in and signing out.
use crate::{
    json::{project, project_input},
    types::{
        SchoolAuthProfile, SchoolConnectOutcome, SchoolCredentialStatus, SchoolCredentials,
        SchoolOtpCode, SchoolSessionSnapshot,
    },
    SdkError, Session,
};

#[uniffi::export]
impl Session {
    pub async fn credential_status(&self) -> Result<SchoolCredentialStatus, SdkError> {
        self.run_blocking(|inner| project(inner.core.auth.status()?))
            .await
    }

    /// Settings' "Save and connect": Core signs in with the entered
    /// credentials and saves them only once the school accepts them. The
    /// outcome says what the Connect form shows.
    pub async fn connect_school(
        &self,
        profile: SchoolAuthProfile,
        credentials: SchoolCredentials,
    ) -> Result<SchoolConnectOutcome, SdkError> {
        self.run(move |inner| async move {
            let (profile, credentials) = (project_input(profile)?, project_input(credentials)?);
            project(inner.core.connect_school(profile, credentials).await?)
        })
        .await
    }

    /// The saved account's current App OTP for the settings dialog; `None`
    /// without one, or while the account is being signed out.
    pub async fn school_otp_code(&self) -> Result<Option<SchoolOtpCode>, SdkError> {
        self.run_blocking(|inner| project(inner.core.school_otp_code()?))
            .await
    }

    /// Forgets the account's credentials and signs it out of this device.
    /// Waits for Core's account barrier: in-flight reads stop, then the
    /// credentials, Core's session and the LMS token go, both accounts'
    /// school views close, and `NativeWebCookies::clear` removes every
    /// school website (the other account's web sign-in too; its next page
    /// gets its identity written again).
    pub async fn delete_credentials(&self, profile: SchoolAuthProfile) -> Result<(), SdkError> {
        self.run(move |inner| async move {
            inner
                .core
                .delete_credentials(project_input(profile)?)
                .await?;
            Ok(())
        })
        .await
    }

    pub async fn school_session(&self) -> Result<SchoolSessionSnapshot, SdkError> {
        self.run_blocking(|inner| project(inner.core.school_session()))
            .await
    }

    /// The person's Retry for a refused account: Core reads the saved
    /// credentials again and signs in once with them.
    pub async fn retry_school(
        &self,
        profile: SchoolAuthProfile,
    ) -> Result<SchoolSessionSnapshot, SdkError> {
        self.run(move |inner| async move {
            project(inner.core.retry_school(project_input(profile)?).await)
        })
        .await
    }
}
