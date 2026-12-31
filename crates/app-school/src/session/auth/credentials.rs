//! The two school accounts, what each signs in with, and what makes such
//! credentials valid.

use super::{totp::otp_config, SchoolAuthError};
use serde::{Deserialize, Serialize};

/// A school account: Science Tokyo's, for the LMS, or Tokyo Tech's, for 教務Web.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum SchoolAuthProfile {
    Science,
    TokyoTech,
}

impl SchoolAuthProfile {
    /// The profile whose sign-in form lives on this exact origin.
    pub(crate) fn for_auth_host(host: &str) -> Option<Self> {
        match host {
            "isct.ex-tic.com" => Some(Self::Science),
            "portal.titech.ac.jp" | "portal.nap.gsic.titech.ac.jp" => Some(Self::TokyoTech),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SchoolCredentials {
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub otp_secret: String,
    #[serde(default)]
    pub matrix: String,
}

impl SchoolCredentials {
    /// Takes the fields the person left blank from the saved credentials.
    pub(super) fn fill_blanks(&mut self, saved: Self) {
        if self.username.trim().is_empty() {
            self.username = saved.username;
        }
        if self.password.is_empty() {
            self.password = saved.password;
        }
        if self.otp_secret.trim().is_empty() {
            self.otp_secret = saved.otp_secret;
        }
        if self.matrix.trim().is_empty() {
            self.matrix = saved.matrix;
        }
    }

    /// Whether the password or the account's second factor is blank.
    pub(super) fn lacks_a_secret(&self, profile: SchoolAuthProfile) -> bool {
        let factor = match profile {
            SchoolAuthProfile::Science => &self.otp_secret,
            SchoolAuthProfile::TokyoTech => &self.matrix,
        };
        self.password.is_empty() || factor.trim().is_empty()
    }

    /// Credentials to keep: everything a sign-in on Core's own needs, the
    /// Science Tokyo App OTP setup included. Only a sign-in the school
    /// accepted saves them, and at Science Tokyo that one always sent it.
    pub(super) fn validate(&mut self, profile: SchoolAuthProfile) -> Result<(), SchoolAuthError> {
        self.validate_input(profile)?;
        if profile == SchoolAuthProfile::Science && self.otp_secret.is_empty() {
            return Err(SchoolAuthError::invalid(
                "Science Tokyo OTP setup link or secret is required.",
            ));
        }
        Ok(())
    }

    /// What a Connect may send: the Science Tokyo OTP setup may be left
    /// out, and the school's pages then say what they need (an emailed code
    /// for an account without App OTP, the App OTP otherwise).
    pub(super) fn validate_input(
        &mut self,
        profile: SchoolAuthProfile,
    ) -> Result<(), SchoolAuthError> {
        self.username = self.username.trim().to_string();
        self.otp_secret = self.otp_secret.trim().replace(' ', "");
        self.matrix = self
            .matrix
            .chars()
            .filter(|character| character.is_ascii_alphabetic())
            .map(|character| character.to_ascii_uppercase())
            .collect();
        if self.username.is_empty() || self.username.len() > 128 {
            return Err(SchoolAuthError::invalid("School username is invalid."));
        }
        if self.password.is_empty() || self.password.len() > 512 {
            return Err(SchoolAuthError::invalid("School password is invalid."));
        }
        if self.otp_secret.len() > 1_024 {
            return Err(SchoolAuthError::invalid("OTP setup value is too large."));
        }
        match profile {
            SchoolAuthProfile::Science => {
                if !self.otp_secret.is_empty() {
                    otp_config(&self.otp_secret)?;
                }
                if !self.matrix.is_empty() {
                    return Err(SchoolAuthError::invalid(
                        "Matrix credentials belong to the Tokyo Tech account.",
                    ));
                }
            }
            SchoolAuthProfile::TokyoTech => {
                if self.matrix.len() != 70 {
                    return Err(SchoolAuthError::invalid(
                        "Matrix must contain 7 rows × 10 columns.",
                    ));
                }
                if !self.otp_secret.is_empty() {
                    return Err(SchoolAuthError::invalid(
                        "The Tokyo Tech account uses Matrix authentication.",
                    ));
                }
            }
        }
        Ok(())
    }
}

pub(super) fn digest(credentials: &SchoolCredentials) -> String {
    use sha2::{Digest, Sha256};
    let text = serde_json::to_string(credentials).unwrap_or_default();
    data_encoding::HEXLOWER.encode(&Sha256::digest(text.as_bytes()))
}

// Undergraduate student numbers identify the guide cohort (e.g. 25Bxxxxx).
// Graduate numbers identify a different degree's entry, so cannot supply this cohort.
pub(super) fn student_admission_year(username: &str) -> Option<i32> {
    let number = username.trim().as_bytes();
    if number.len() != 8
        || !matches!(number[2], b'B' | b'b')
        || !number[..2]
            .iter()
            .chain(number[3..].iter())
            .all(u8::is_ascii_digit)
    {
        return None;
    }
    Some(2000 + i32::from(number[0] - b'0') * 10 + i32::from(number[1] - b'0'))
}
