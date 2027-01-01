//! Device-local OTP import. QR pixels and camera handles stay in the shell.
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]
use base64::{engine::general_purpose, Engine};
use prost::Message;
use serde::Serialize;
use url::Url;

#[derive(Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct OtpImportAccount {
    pub label: String,
    pub issuer: String,
    /// Sensitive: only the selected value enters the unsaved credential draft.
    pub setup: String,
}
#[derive(Debug, thiserror::Error, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum OtpImportError {
    #[error("This is not a supported authenticator QR code.")]
    Invalid,
    #[error("Export only your school account, then scan its QR code again.")]
    MultiplePages,
    #[error("This account uses an unsupported verification code format.")]
    Unsupported,
}

impl app_rules::error::Coded for OtpImportError {
    fn code(&self) -> app_rules::error::ErrorCode {
        use app_rules::error::ErrorCode as C;
        match self {
            Self::Invalid => C::OtpImportInvalid,
            Self::MultiplePages => C::OtpImportMultiple,
            Self::Unsupported => C::OtpImportUnsupported,
        }
    }
}

// Google Authenticator's transfer payload is protobuf, not an otpauth URL.
// prost owns wire decoding and rejects malformed/truncated fields.
#[derive(Clone, PartialEq, Message)]
struct Migration {
    #[prost(message, repeated, tag = "1")]
    accounts: Vec<Parameters>,
    #[prost(int32, tag = "2")]
    version: i32,
    #[prost(int32, tag = "3")]
    batch_size: i32,
    #[prost(int32, tag = "4")]
    batch_index: i32,
    #[prost(int32, tag = "5")]
    batch_id: i32,
}
#[derive(Clone, PartialEq, Message)]
struct Parameters {
    #[prost(bytes = "vec", tag = "1")]
    secret: Vec<u8>,
    #[prost(string, tag = "2")]
    name: String,
    #[prost(string, tag = "3")]
    issuer: String,
    #[prost(int32, tag = "4")]
    algorithm: i32,
    #[prost(int32, tag = "5")]
    digits: i32,
    #[prost(int32, tag = "6")]
    kind: i32,
    #[prost(int64, tag = "7")]
    counter: i64,
}

pub fn import_otp(raw: &str) -> Result<Vec<OtpImportAccount>, OtpImportError> {
    let raw = raw.trim();
    if raw.len() > 64 * 1024 {
        return Err(OtpImportError::Invalid);
    }
    if !raw.contains("://") {
        return Ok(vec![bare_secret(raw)?]);
    }
    let url = Url::parse(raw).map_err(|_| OtpImportError::Invalid)?;
    match (url.scheme(), url.host_str()) {
        ("otpauth", Some("totp")) => Ok(vec![setup_link(raw, &url)?]),
        ("otpauth-migration", Some("offline")) => Migration::parse(&url)?.accounts(),
        _ => Err(OtpImportError::Invalid),
    }
}

/// A bare Base32 secret, as TitechApp's Export OTP Secret copies it: checked
/// here like a link, so every shell rejects a wrong paste before Connect.
fn bare_secret(raw: &str) -> Result<OtpImportAccount, OtpImportError> {
    let setup = raw.replace([' ', '-'], "");
    super::otp_config(&setup).map_err(|_| OtpImportError::Invalid)?;
    Ok(OtpImportAccount {
        label: String::new(),
        issuer: String::new(),
        setup,
    })
}

/// An `otpauth://totp/` link of one account.
fn setup_link(raw: &str, url: &Url) -> Result<OtpImportAccount, OtpImportError> {
    super::otp_config(raw).map_err(|_| OtpImportError::Invalid)?;
    let label = percent_encoding::percent_decode_str(url.path().trim_start_matches('/'))
        .decode_utf8()
        .map_err(|_| OtpImportError::Invalid)?
        .into_owned();
    Ok(OtpImportAccount {
        label,
        issuer: query_value(url, "issuer").unwrap_or_default(),
        setup: raw.into(),
    })
}

fn query_value(url: &Url, name: &str) -> Option<String> {
    url.query_pairs()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
}

impl Migration {
    /// The one page of a Google Authenticator export of one account or more.
    fn parse(url: &Url) -> Result<Self, OtpImportError> {
        let encoded = query_value(url, "data").ok_or(OtpImportError::Invalid)?;
        let bytes = general_purpose::STANDARD
            .decode(&encoded)
            .or_else(|_| general_purpose::URL_SAFE.decode(&encoded))
            .map_err(|_| OtpImportError::Invalid)?;
        let export = Self::decode(bytes.as_slice()).map_err(|_| OtpImportError::Invalid)?;
        if export.batch_size > 1 || export.batch_index != 0 {
            return Err(OtpImportError::MultiplePages);
        }
        // Google Authenticator writes version 1, and version 2 since 2024
        // with the same account fields.
        if !(1..=2).contains(&export.version)
            || export.batch_size != 1
            || export.accounts.is_empty()
            || export.accounts.len() > 50
        {
            return Err(OtpImportError::Invalid);
        }
        Ok(export)
    }

    fn accounts(self) -> Result<Vec<OtpImportAccount>, OtpImportError> {
        self.accounts
            .into_iter()
            .map(Parameters::into_account)
            .collect()
    }
}

impl Parameters {
    /// The account with its setup as an `otpauth://` link. Time-based codes
    /// only, of a kind the school's sign-in can use.
    fn into_account(self) -> Result<OtpImportAccount, OtpImportError> {
        if self.kind != 2 {
            return Err(OtpImportError::Unsupported);
        }
        let algorithm = match self.algorithm {
            1 => "SHA1",
            2 => "SHA256",
            3 => "SHA512",
            _ => return Err(OtpImportError::Unsupported),
        };
        let digits = match self.digits {
            1 => "6",
            2 => "8",
            _ => return Err(OtpImportError::Unsupported),
        };
        if !(10..=128).contains(&self.secret.len())
            || self.name.len() > 512
            || self.issuer.len() > 512
        {
            return Err(OtpImportError::Invalid);
        }

        let mut setup = Url::parse("otpauth://totp/").map_err(|_| OtpImportError::Invalid)?;
        setup.set_path(&self.name);
        setup.query_pairs_mut().extend_pairs([
            ("secret", data_encoding::BASE32_NOPAD.encode(&self.secret).as_str()),
            ("issuer", self.issuer.as_str()),
            ("algorithm", algorithm),
            ("digits", digits),
            ("period", "30"),
        ]);
        let setup = setup.to_string();
        super::otp_config(&setup).map_err(|_| OtpImportError::Invalid)?;
        Ok(OtpImportAccount {
            label: self.name,
            issuer: self.issuer,
            setup,
        })
    }
}

#[cfg(test)]
#[path = "../../tests/school__session__auth__otp_import.rs"]
mod tests;
