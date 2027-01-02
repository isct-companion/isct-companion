//! Reads the authenticator accounts and Matrix text a person brings in, before
//! anything is saved.
use crate::{json::project, SdkError};

/// One authenticator account read from a setup link or a transfer QR code.
#[derive(Clone, Debug, uniffi::Record)]
pub struct OtpImportAccount {
    pub label: String,
    pub issuer: String,
    /// Sensitive: pass only the chosen account's value to `connectSchool`.
    pub setup: String,
}

/// Reads a decoded QR payload or pasted text: an `otpauth://totp` link or a
/// Google Authenticator transfer (`otpauth-migration://`). QR pixels and the
/// camera stay in the shell.
#[uniffi::export]
pub fn import_otp(payload: String) -> Result<Vec<OtpImportAccount>, SdkError> {
    Ok(app_core::school::import_otp(&payload)?
        .into_iter()
        .map(|account| OtpImportAccount {
            label: account.label,
            issuer: account.issuer,
            setup: account.setup,
        })
        .collect())
}

/// Reads pasted Matrix text into the 70 cells in row order: letters along
/// rows, or titech-app's export (a JSON array down columns).
#[uniffi::export]
pub fn parse_matrix_text(text: String) -> Result<crate::types::MatrixPaste, SdkError> {
    project(app_core::school::parse_matrix_text(&text)?)
}
