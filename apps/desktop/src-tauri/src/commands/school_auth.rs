//! Credential commands keep potentially interactive OS vault calls off the UI thread.
use crate::require_local_main;
use crate::CommandError;
use app_core::account_setup::{SetupProgress, SetupStep};
use app_core::school::{
    SchoolAuthError, SchoolAuthProfile, SchoolAuthService, SchoolCredentialStatus,
    SchoolCredentials,
};
use std::sync::Arc;

// Do not share the database command gate: a Keychain prompt must never block
// workspace loading. SchoolAuthService already serializes credential changes.
async fn with_credentials<T: Send + 'static>(
    service: Arc<SchoolAuthService>,
    operation: impl FnOnce(&SchoolAuthService) -> Result<T, SchoolAuthError> + Send + 'static,
) -> Result<T, CommandError> {
    tauri::async_runtime::spawn_blocking(move || operation(&service))
        .await
        .map_err(CommandError::join)?
        .map_err(CommandError::from)
}

#[tauri::command]
pub(crate) async fn school_credential_status(
    webview: tauri::Webview,
    service: tauri::State<'_, std::sync::Arc<SchoolAuthService>>,
) -> Result<SchoolCredentialStatus, CommandError> {
    require_local_main(&webview)?;
    with_credentials(service.inner().clone(), |service| service.status()).await
}

/// Settings' "Save and connect": Core signs in with the entered credentials,
/// saves them once the school accepts them, and says how it ended.
#[tauri::command]
pub(crate) async fn connect_school(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    profile: SchoolAuthProfile,
    credentials: SchoolCredentials,
) -> Result<app_core::school::SchoolConnectOutcome, CommandError> {
    require_local_main(&webview)?;
    let core = crate::core_ports::core(&app);
    crate::core_ports::runtime(&app)
        .run(async move { core.connect_school(profile, credentials).await })
        .await?
        .map_err(CommandError::from)
}

#[tauri::command]
pub(crate) async fn delete_credentials(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    profile: SchoolAuthProfile,
) -> Result<bool, CommandError> {
    require_local_main(&webview)?;
    let core = crate::core_ports::core(&app);
    crate::core_ports::runtime(&app)
        .run(async move { core.delete_credentials(profile).await })
        .await?
        .map_err(CommandError::from)
}

/// The account's Retry: Core reads the saved credentials again and signs in
/// once with them, through a refusal on record.
#[tauri::command]
pub(crate) async fn retry_school(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    profile: SchoolAuthProfile,
) -> Result<app_core::school::SchoolSessionSnapshot, CommandError> {
    require_local_main(&webview)?;
    let core = crate::core_ports::core(&app);
    crate::core_ports::runtime(&app)
        .run(async move { core.retry_school(profile).await })
        .await
        .map_err(CommandError::from)
}

#[tauri::command]
pub(crate) async fn school_otp_code(
    webview: tauri::Webview,
    app: tauri::AppHandle,
) -> Result<Option<app_core::school::SchoolOtpCode>, CommandError> {
    require_local_main(&webview)?;
    let core = crate::core_ports::core(&app);
    tauri::async_runtime::spawn_blocking(move || core.school_otp_code())
        .await
        .map_err(CommandError::join)?
        .map_err(CommandError::from)
}

#[tauri::command]
pub(crate) fn school_session_snapshot(
    webview: tauri::Webview,
    app: tauri::AppHandle,
) -> Result<app_core::school::SchoolSessionSnapshot, CommandError> {
    require_local_main(&webview)?;
    Ok(crate::core_ports::core(&app).school_session())
}

/// Pasted Matrix text as the 70 cells in row order, and whether it was
/// titech-app's column-order export. Local parsing only.
#[tauri::command]
pub(crate) fn parse_school_matrix(
    webview: tauri::Webview,
    text: String,
) -> Result<app_core::school::MatrixPaste, CommandError> {
    require_local_main(&webview)?;
    app_core::school::parse_matrix_text(&text).map_err(CommandError::from)
}

/// Import is local parsing only; saving still requires the credential intent.
#[tauri::command]
pub(crate) fn import_school_otp(
    webview: tauri::Webview,
    payload: String,
) -> Result<Vec<app_core::school::OtpImportAccount>, CommandError> {
    require_local_main(&webview)?;
    Ok(app_core::school::import_otp(&payload)?)
}

/// The step of the account form an agent asked for, once: read when the event
/// `account-setup` arrives and when the page starts listening.
#[tauri::command]
pub(crate) fn take_account_setup(
    webview: tauri::Webview,
    app: tauri::AppHandle,
) -> Result<Option<SetupStep>, CommandError> {
    require_local_main(&webview)?;
    Ok(crate::core_ports::core(&app).take_account_setup())
}

/// How far the person got in an account's form, for the agent that helps.
#[tauri::command]
pub(crate) fn report_account_setup(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    profile: SchoolAuthProfile,
    progress: SetupProgress,
) -> Result<(), CommandError> {
    require_local_main(&webview)?;
    crate::core_ports::core(&app).report_account_setup(profile, progress);
    Ok(())
}
