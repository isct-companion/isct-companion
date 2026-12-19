//! The encrypted school-credential backup in Google Drive: its file
//! contract and the one flow every shell drives through [`CredentialBackup`].

use super::document::{DocumentError, DocumentFuture};
use super::google_drive::{DriveAuthorization, GoogleDrive};
use app_infra::vault::{SecretError, SecretVault};
use app_rules::error::{named, Coded, ErrorCode};
use app_school::session::auth::SchoolAuthError;
use app_school::session::SchoolSessions;
use base64::Engine;
use ring::{
    aead, pbkdf2,
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::num::NonZeroU32;
use thiserror::Error;

pub(crate) const FILE_NAME: &str = "IsctCompanion.credentials.json";
pub const PASSWORD_ACCOUNT: &str = "cloud-credential-sync";
const FORMAT: &str = "IsctCompanion.credentials";
const FORMAT_VERSION: u64 = 1;
const KDF: &str = "pbkdf2-sha256";
const KDF_ITERATIONS: u32 = 600_000;
const CIPHER: &str = "aes-256-gcm";
const AAD: &[u8] = b"IsctCompanion.credentials.v1";
const SALT_BYTES: usize = 16;
const NONCE_BYTES: usize = 12;
const TAG_BYTES: usize = 16;
const MAX_PLAINTEXT_BYTES: usize = 64 * 1024;

/// Characters a newly chosen password must have. The file holds every sign-in
/// factor, so a passphrase is welcome; the cap only bounds what a guess costs.
pub const PASSWORD_LENGTH: PasswordLength = PasswordLength { min: 12, max: 128 };

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct PasswordLength {
    pub min: usize,
    pub max: usize,
}

#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum CredentialEncryptionError {
    #[error("Encryption password must be 12–128 characters.")]
    InvalidPassword,
    #[error("Secure random data could not be generated.")]
    RandomUnavailable,
    #[error("Encrypted credential KDF is invalid.")]
    InvalidKdf,
    #[error("Credential encryption setup failed.")]
    Setup,
    #[error("Credential encryption failed.")]
    Encryption,
    #[error("Encrypted credentials could not be encoded.")]
    Encoding,
}

impl Coded for CredentialEncryptionError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::InvalidPassword => ErrorCode::CloudPasswordLength,
            _ => ErrorCode::Internal,
        }
    }

    fn params(&self) -> HashMap<String, String> {
        match self {
            Self::InvalidPassword => named([
                ("min", PASSWORD_LENGTH.min.to_string()),
                ("max", PASSWORD_LENGTH.max.to_string()),
            ]),
            _ => HashMap::new(),
        }
    }
}

#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum CredentialDecryptionError {
    #[error("Encryption password cannot unlock any backup.")]
    InvalidPassword,
    #[error("Encrypted credential file is invalid.")]
    InvalidFile,
    #[error("Encrypted credential file version is unsupported.")]
    UnsupportedFormat,
    #[error("Encrypted credential salt is invalid.")]
    InvalidSalt,
    #[error("Encrypted credential nonce is invalid.")]
    InvalidNonce,
    #[error("Encrypted credential payload is invalid.")]
    InvalidPayload,
    #[error("Encrypted credential KDF is invalid.")]
    InvalidKdf,
    #[error("Credential decryption setup failed.")]
    Setup,
    #[error("Credential decryption failed. Check the encryption password.")]
    Authentication,
    #[error("Decrypted credential payload is invalid.")]
    InvalidPlaintext,
}

impl Coded for CredentialDecryptionError {
    fn code(&self) -> ErrorCode {
        match self {
            CredentialDecryptionError::InvalidPassword
            | CredentialDecryptionError::Authentication => ErrorCode::CloudPasswordWrong,
            CredentialDecryptionError::Setup => ErrorCode::Internal,
            _ => ErrorCode::CloudCredentialFile,
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct EncryptedCredentialFile {
    format: String,
    format_version: u64,
    kdf: String,
    iterations: u32,
    salt: String,
    cipher: String,
    nonce: String,
    ciphertext: String,
}

fn validate_password(password: &str) -> Result<(), CredentialEncryptionError> {
    let length = password.chars().count();
    if !(PASSWORD_LENGTH.min..=PASSWORD_LENGTH.max).contains(&length)
        || password.chars().any(char::is_control)
    {
        return Err(CredentialEncryptionError::InvalidPassword);
    }
    Ok(())
}

/// A backup opens with the password it was made with, which earlier versions
/// allowed from 8 characters; a wrong one fails the authentication tag.
fn unlockable(password: &str) -> bool {
    !password.is_empty()
        && password.chars().count() <= PASSWORD_LENGTH.max
        && !password.chars().any(char::is_control)
}

pub(crate) fn encrypt(payload: &str, password: &str) -> Result<Vec<u8>, CredentialEncryptionError> {
    validate_password(password)?;
    let random = SystemRandom::new();
    let mut salt = [0u8; SALT_BYTES];
    let mut nonce = [0u8; NONCE_BYTES];
    random
        .fill(&mut salt)
        .map_err(|_| CredentialEncryptionError::RandomUnavailable)?;
    random
        .fill(&mut nonce)
        .map_err(|_| CredentialEncryptionError::RandomUnavailable)?;
    encrypt_with_parameters(payload, password, salt, nonce)
}

fn encrypt_with_parameters(
    payload: &str,
    password: &str,
    salt: [u8; SALT_BYTES],
    nonce: [u8; NONCE_BYTES],
) -> Result<Vec<u8>, CredentialEncryptionError> {
    encrypt_bytes_with_parameters(payload.as_bytes(), password, salt, nonce)
}

fn encrypt_bytes_with_parameters(
    payload: &[u8],
    password: &str,
    salt: [u8; SALT_BYTES],
    nonce: [u8; NONCE_BYTES],
) -> Result<Vec<u8>, CredentialEncryptionError> {
    let key = derive_key(password, &salt, KDF_ITERATIONS)
        .map_err(|_| CredentialEncryptionError::InvalidKdf)?;
    let key = aead::UnboundKey::new(&aead::AES_256_GCM, &key)
        .map_err(|_| CredentialEncryptionError::Setup)?;
    let key = aead::LessSafeKey::new(key);
    let mut ciphertext = payload.to_vec();
    key.seal_in_place_append_tag(
        aead::Nonce::assume_unique_for_key(nonce),
        aead::Aad::from(AAD),
        &mut ciphertext,
    )
    .map_err(|_| CredentialEncryptionError::Encryption)?;
    let encode = base64::engine::general_purpose::STANDARD;
    serde_json::to_vec_pretty(&EncryptedCredentialFile {
        format: FORMAT.into(),
        format_version: FORMAT_VERSION,
        kdf: KDF.into(),
        iterations: KDF_ITERATIONS,
        salt: encode.encode(salt),
        cipher: CIPHER.into(),
        nonce: encode.encode(nonce),
        ciphertext: encode.encode(ciphertext),
    })
    .map_err(|_| CredentialEncryptionError::Encoding)
}

pub(crate) fn decrypt(bytes: &[u8], password: &str) -> Result<String, CredentialDecryptionError> {
    if !unlockable(password) {
        return Err(CredentialDecryptionError::InvalidPassword);
    }
    let file: EncryptedCredentialFile =
        serde_json::from_slice(bytes).map_err(|_| CredentialDecryptionError::InvalidFile)?;
    if file.format != FORMAT
        || file.format_version != FORMAT_VERSION
        || file.kdf != KDF
        || file.iterations != KDF_ITERATIONS
        || file.cipher != CIPHER
    {
        return Err(CredentialDecryptionError::UnsupportedFormat);
    }
    let decode = base64::engine::general_purpose::STANDARD;
    let salt = decode
        .decode(file.salt)
        .map_err(|_| CredentialDecryptionError::InvalidSalt)?;
    if salt.len() != SALT_BYTES {
        return Err(CredentialDecryptionError::InvalidSalt);
    }
    let nonce: [u8; NONCE_BYTES] = decode
        .decode(file.nonce)
        .map_err(|_| CredentialDecryptionError::InvalidNonce)?
        .try_into()
        .map_err(|_| CredentialDecryptionError::InvalidNonce)?;
    let mut ciphertext = decode
        .decode(file.ciphertext)
        .map_err(|_| CredentialDecryptionError::InvalidPayload)?;
    if !(TAG_BYTES..=(MAX_PLAINTEXT_BYTES + TAG_BYTES)).contains(&ciphertext.len()) {
        return Err(CredentialDecryptionError::InvalidPayload);
    }
    let key = derive_key(password, &salt, file.iterations)
        .map_err(|_| CredentialDecryptionError::InvalidKdf)?;
    let key = aead::UnboundKey::new(&aead::AES_256_GCM, &key)
        .map_err(|_| CredentialDecryptionError::Setup)?;
    let key = aead::LessSafeKey::new(key);
    let plaintext = key
        .open_in_place(
            aead::Nonce::assume_unique_for_key(nonce),
            aead::Aad::from(AAD),
            &mut ciphertext,
        )
        .map_err(|_| CredentialDecryptionError::Authentication)?;
    String::from_utf8(plaintext.to_vec()).map_err(|_| CredentialDecryptionError::InvalidPlaintext)
}

fn derive_key(password: &str, salt: &[u8], iterations: u32) -> Result<[u8; 32], ()> {
    let iterations = NonZeroU32::new(iterations).ok_or(())?;
    let mut key = [0u8; 32];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        iterations,
        salt,
        password.as_bytes(),
        &mut key,
    );
    Ok(key)
}

#[derive(Debug, Error)]
pub enum CredentialBackupError {
    #[error(transparent)]
    Encryption(#[from] CredentialEncryptionError),
    #[error(transparent)]
    Decryption(#[from] CredentialDecryptionError),
    #[error(transparent)]
    Cloud(#[from] DocumentError),
    #[error(transparent)]
    Vault(#[from] SecretError),
    #[error(transparent)]
    School(#[from] SchoolAuthError),
    /// Another device deleted the copy.
    #[error("There is no encrypted credential copy.")]
    Missing,
}

impl Coded for CredentialBackupError {
    fn code(&self) -> ErrorCode {
        self.inner()
            .map_or(ErrorCode::CloudCredentialMissing, |inner| inner.code())
    }

    fn params(&self) -> HashMap<String, String> {
        self.inner().map(|inner| inner.params()).unwrap_or_default()
    }
}
impl CredentialBackupError {
    fn inner(&self) -> Option<&dyn Coded> {
        Some(match self {
            Self::Encryption(e) => e,
            Self::Decryption(e) => e,
            Self::Cloud(e) => e,
            Self::Vault(e) => e,
            Self::School(e) => e,
            Self::Missing => return None,
        })
    }
}

/// The credential sync of this device, as the settings show it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum CredentialBackupState {
    /// The cloud holds no copy.
    Off,
    /// The cloud holds a copy this device's password, if it has one, does not
    /// open: another device made it, or has changed the password since.
    Locked,
    On,
}

/// Where the encrypted file is kept: Google Drive's app-data folder. iCloud
/// has none, since Apple devices share logins through iCloud Keychain.
pub trait CredentialFiles: Send + Sync {
    fn read<'a>(&'a self, name: &'a str) -> DocumentFuture<'a, Option<Vec<u8>>>;
    fn write<'a>(&'a self, name: &'a str, bytes: Vec<u8>) -> DocumentFuture<'a, ()>;
    /// Deletes the file; one that is already gone is no error.
    fn delete<'a>(&'a self, name: &'a str) -> DocumentFuture<'a, ()>;
}

impl<A: DriveAuthorization> CredentialFiles for GoogleDrive<A> {
    fn read<'a>(&'a self, name: &'a str) -> DocumentFuture<'a, Option<Vec<u8>>> {
        Box::pin(self.read_file(name))
    }

    fn write<'a>(&'a self, name: &'a str, bytes: Vec<u8>) -> DocumentFuture<'a, ()> {
        Box::pin(self.write_file(name, bytes))
    }

    fn delete<'a>(&'a self, name: &'a str) -> DocumentFuture<'a, ()> {
        Box::pin(self.delete_file(name))
    }
}

pub fn saved_password(vault: &dyn SecretVault) -> Result<Option<String>, SecretError> {
    vault.load(PASSWORD_ACCOUNT)
}

/// The credential backup of one device. Its password lives in the device
/// vault and is saved only after the backup it opened or wrote succeeded, so
/// a failed attempt never leaves the two disagreeing.
pub struct CredentialBackup<'a, V, F> {
    vault: &'a V,
    files: &'a F,
}

impl<'a, V: SecretVault, F: CredentialFiles> CredentialBackup<'a, V, F> {
    pub fn new(vault: &'a V, files: &'a F) -> Self {
        Self { vault, files }
    }

    /// Any device may change the password or delete the copy, so a password
    /// kept here counts only if it opens what the cloud holds now. Without a
    /// connection it is taken to be what it last was.
    pub async fn state(&self) -> Result<CredentialBackupState, CredentialBackupError> {
        let password = saved_password(self.vault)?;
        let copy = match self.files.read(FILE_NAME).await {
            Err(_) if password.is_some() => return Ok(CredentialBackupState::On),
            copy => copy?,
        };
        Ok(match (copy, password) {
            (None, _) => CredentialBackupState::Off,
            (Some(bytes), Some(password)) if decrypt(&bytes, &password).is_ok() => {
                CredentialBackupState::On
            }
            _ => CredentialBackupState::Locked,
        })
    }

    /// Opens an existing copy with `password` and adds the logins this device
    /// lacks; without one, encrypts this device's verified logins under
    /// `password`, a new one. A copy is never overwritten here.
    pub async fn enable(
        &self,
        password: &str,
        school: &SchoolSessions,
    ) -> Result<(), CredentialBackupError> {
        let generations = school.credential_generations();
        if let Some(bytes) = self.files.read(FILE_NAME).await? {
            school
                .import_credentials(decrypt(&bytes, password)?, generations)
                .await?;
        } else {
            let encrypted = encrypt(&school.export_credentials()?, password)?;
            self.files.write(FILE_NAME, encrypted).await?;
        }
        Ok(self.vault.store(PASSWORD_ACCOUNT, password)?)
    }

    /// Encrypts the copy again under `new`, for whoever knows `current`. This
    /// device's logins replace the copy's older ones; an account only the
    /// copy has stays in it. Other devices ask for the new password next.
    pub async fn change_password(
        &self,
        current: &str,
        new: &str,
        school: &SchoolSessions,
    ) -> Result<(), CredentialBackupError> {
        validate_password(new)?;
        let bytes = self
            .files
            .read(FILE_NAME)
            .await?
            .ok_or(CredentialBackupError::Missing)?;
        let logins = school.export_credentials_over(&decrypt(&bytes, current)?)?;
        self.files.write(FILE_NAME, encrypt(&logins, new)?).await?;
        Ok(self.vault.store(PASSWORD_ACCOUNT, new)?)
    }

    /// Forgets this device's password; the copy stays for other devices.
    pub fn disable(&self) -> Result<(), CredentialBackupError> {
        Ok(self.vault.delete(PASSWORD_ACCOUNT)?)
    }

    /// Deletes the copy, which turns the sync off on every device. It asks
    /// for no password: a forgotten one is a reason to delete. Logins saved
    /// on devices stay.
    pub async fn delete(&self) -> Result<(), CredentialBackupError> {
        self.files.delete(FILE_NAME).await?;
        self.disable()
    }
}

#[cfg(test)]
#[path = "../tests/jobs__cloud__credentials.rs"]
mod tests;
