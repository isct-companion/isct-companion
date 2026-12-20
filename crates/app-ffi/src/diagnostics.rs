//! Process-wide application log. A free function, not a `Session` method, so
//! a shell can still export the log when opening the session failed.
use crate::SdkError;

/// Core's redacted log as text; `about` names the app build and platform.
#[uniffi::export]
pub fn export_application_logs(about: String) -> Result<String, SdkError> {
    Ok(app_core::process::diagnostics::export_text(&about)?)
}

/// The feedback form, with this build's `version` and `device` filled in, in the
/// app's UI `language`.
#[uniffi::export]
pub fn feedback_form_url(version: String, device: String, language: String) -> String {
    app_core::about::feedback::form_url(
        app_core::about::feedback::Topic::General,
        &version,
        &device,
        &language,
    )
}
