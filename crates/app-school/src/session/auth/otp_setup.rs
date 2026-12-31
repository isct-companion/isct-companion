use super::{
    otp_enrollment::AccountOtp,
    totp::{otp_config, otp_setup_uri},
    SchoolAuthError, SchoolAuthProfile, SchoolAuthService,
};

/// The OTP setup being typed, checked and without its spaces, to copy. It is
/// the person's own entry, not a saved secret.
pub fn otp_draft_text(draft: &str) -> Result<String, SchoolAuthError> {
    let text = draft.trim().replace(' ', "");
    if text.is_empty() {
        return Err(SchoolAuthError::invalid("Set up school verification codes before copying."));
    }
    if text.len() > 1_024 {
        return Err(SchoolAuthError::invalid("OTP setup is too long."));
    }
    otp_config(&text)?;
    Ok(text)
}

impl SchoolAuthService {
    /// The saved account's setup, or an enrollment's before Connect.
    pub(super) fn saved_otp(&self) -> Result<Option<AccountOtp>, SchoolAuthError> {
        let Some(saved) = self.load(SchoolAuthProfile::Science)? else {
            return self.enrolled_otp();
        };
        Ok(Some(AccountOtp {
            username: saved.username,
            secret: saved.otp_secret,
        }))
    }

    /// The saved setup as it was entered, an enrollment's before Connect
    /// too. Shells reach this and the exports below through `saved_secrets`,
    /// behind the device check.
    pub fn otp_setup_text(&self) -> Result<String, SchoolAuthError> {
        let saved = self.saved_otp()?.map(|otp| otp.secret).unwrap_or_default();
        otp_draft_text(&saved)
    }

    /// Add an OTP to another authenticator only after the school accepted
    /// the full account. Enrollment-only seeds are kept for Connect, not export.
    pub fn otp_setup_link(&self) -> Result<String, SchoolAuthError> {
        if self.sign_out_pending(SchoolAuthProfile::Science) {
            return Err(SchoolAuthError::SignOutIncomplete(
                "OTP export is unavailable while signing out.".into(),
            ));
        }
        let credentials = self.load(SchoolAuthProfile::Science)?.ok_or_else(|| {
            SchoolAuthError::invalid(
                "Connect the school account before adding its OTP to an authenticator.",
            )
        })?;
        Ok(otp_setup_uri(&credentials.otp_secret, &credentials.username))
    }

    /// `otp_setup_link` as an SVG QR code, for a phone to scan from the desktop.
    pub fn otp_setup_qr(&self) -> Result<String, SchoolAuthError> {
        let code = qrcode::QrCode::new(self.otp_setup_link()?)
            .map_err(|_| SchoolAuthError::invalid("OTP setup is too long."))?;
        Ok(code
            .render::<qrcode::render::svg::Color>()
            .min_dimensions(240, 240)
            .build())
    }
}

#[cfg(test)]
#[path = "../../tests/school__session__auth__otp_setup.rs"]
mod tests;
