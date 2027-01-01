//! The copy of the person's document each cloud keeps
//! (`merge::document`), and how it follows from the file older versions kept.

use super::{CloudCopy, CloudFuture, CloudProvider, CloudSyncError, CloudTransport};
use app_rules::{
    error::{Coded, CoreFailure, ErrorCode, RuleError},
    merge::{document, old_copy},
    workspace::backup::{parse_import, MIN_BACKUP_SCHEMA_VERSION},
};
use automerge::AutoCommit;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::{future::Future, pin::Pin};

/// Every provider stores the document under this one name.
pub(super) const CLOUD_FILE_NAME: &str = "IsctCompanion.automerge";
/// What versions with backup formats up to 10 keep: a JSON envelope with the
/// records and their earlier copies. It stays, for its content, but says it
/// has format 11: those versions then stop syncing and ask for an update,
/// where they would go on writing a file no one reads.
const OLD_FILE_NAME: &str = "IsctCompanion.json";
/// In the old file's records: the format they still have.
const CONVERTED_FROM: &str = "convertedFrom";
/// The first schema the old clients refuse. Local backup formats evolve independently.
const CLOSED_SCHEMA: u64 = 11;
pub(crate) const MAX_DOCUMENT_BYTES: usize = 25 * 1024 * 1024;
/// Where Apple devices keep the objects: a record of this type for each, in
/// this container's private database, with its bytes in an asset field. The
/// Mac and iOS apps must both use these, so they are named once here.
pub const CLOUDKIT_CONTAINER: &str = "iCloud.app.isctcompanion";
pub const CLOUDKIT_RECORD_TYPE: &str = "IsctCompanionBackup";
pub const CLOUDKIT_ASSET_KEY: &str = "payload";

pub type DocumentFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, DocumentError>> + Send + 'a>>;

#[derive(Clone, Debug, thiserror::Error, Eq, PartialEq)]
pub enum DocumentError {
    #[error("Cloud workspace is not valid JSON.")]
    InvalidJson,
    #[error("Cloud workspace format is invalid or unsupported.")]
    InvalidFormat,
    /// A copy a newer build wrote, in a format this build neither reads nor
    /// overwrites.
    #[error("The cloud copy uses backup format {found}.")]
    NewerFormat { found: u64 },
    #[error("Cloud copy changed; retrying sync.")]
    Conflict,
    #[error("Cloud copy keeps changing; sync will retry automatically.")]
    ConflictExhausted,
    #[error("Cloud version no longer exists.")]
    VersionMissing,
    #[error("Cloud workspace exceeds the size limit.")]
    TooLarge,
    /// The provider could not be reached or used, under the code of what
    /// failed: the network, the vault, the sign-in or the shell's own store.
    #[error("{}", .0.detail)]
    Failed(CoreFailure),
}

impl Coded for DocumentError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::InvalidJson | Self::InvalidFormat | Self::NewerFormat { .. } => {
                ErrorCode::CloudFormat
            }
            Self::Conflict => ErrorCode::Conflict,
            Self::ConflictExhausted => ErrorCode::CloudConflictExhausted,
            Self::VersionMissing => ErrorCode::CloudVersionMissing,
            Self::TooLarge => ErrorCode::CloudTooLarge,
            Self::Failed(failure) => failure.code,
        }
    }

    fn params(&self) -> HashMap<String, String> {
        match self {
            Self::Failed(failure) => failure.params.clone(),
            _ => HashMap::new(),
        }
    }
}

impl DocumentError {
    pub fn failed(code: ErrorCode, detail: impl Into<String>) -> Self {
        Self::Failed(CoreFailure::new(code, detail))
    }
}

impl From<app_school::hosts::NetError> for DocumentError {
    fn from(error: app_school::hosts::NetError) -> Self {
        Self::Failed(CoreFailure::of(&error))
    }
}

impl From<app_infra::vault::SecretError> for DocumentError {
    fn from(error: app_infra::vault::SecretError) -> Self {
        Self::Failed(CoreFailure::of(&error))
    }
}

impl From<app_infra::oauth::OAuthError> for DocumentError {
    fn from(error: app_infra::oauth::OAuthError) -> Self {
        Self::Failed(CoreFailure::of(&error))
    }
}

/// A copy whose bytes are no document of this app.
pub(super) fn unreadable(error: impl Into<RuleError>) -> DocumentError {
    log::warn!(target: "app_jobs::cloud", "The cloud copy cannot be read: {}", error.into());
    DocumentError::InvalidFormat
}

/// A stored object and the provider's opaque change tag for it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StoredObject {
    pub bytes: Vec<u8>,
    pub tag: String,
}

/// A provider that keeps named objects with change tags (CloudKit records or
/// Drive files). Implementations move bytes only; what they hold, size limits
/// and merges stay in `DocumentCloud`.
pub trait ObjectStore: Send + Sync {
    /// The objects of that name: one at most, except where names are not
    /// unique (Drive).
    fn read<'a>(
        &'a self,
        provider: CloudProvider,
        name: &'a str,
    ) -> DocumentFuture<'a, Vec<StoredObject>>;

    /// Stores `bytes` in place of the objects with the tags `replaces`, or as
    /// a new object without any. Return `DocumentError::Conflict` if what is
    /// stored has changed since it was read.
    fn write<'a>(
        &'a self,
        provider: CloudProvider,
        name: &'a str,
        bytes: Vec<u8>,
        replaces: Vec<String>,
    ) -> DocumentFuture<'a, ()>;

    fn disconnect(&self, provider: CloudProvider) -> Result<(), DocumentError>;
}

/// One `ObjectStore` over a separate store per provider, for a shell that has
/// several (CloudKit and Drive on Apple devices).
#[derive(Default)]
pub struct Providers(Vec<(CloudProvider, Box<dyn ObjectStore>)>);

impl Providers {
    pub fn with(mut self, provider: CloudProvider, store: impl ObjectStore + 'static) -> Self {
        self.0.push((provider, Box::new(store)));
        self
    }

    fn store(&self, provider: CloudProvider) -> Result<&dyn ObjectStore, DocumentError> {
        self.0
            .iter()
            .find(|(candidate, _)| *candidate == provider)
            .map(|(_, store)| store.as_ref())
            .ok_or_else(|| {
                DocumentError::failed(
                    ErrorCode::Unavailable,
                    "This cloud provider is not available.",
                )
            })
    }
}

impl ObjectStore for Providers {
    fn read<'a>(
        &'a self,
        provider: CloudProvider,
        name: &'a str,
    ) -> DocumentFuture<'a, Vec<StoredObject>> {
        match self.store(provider) {
            Ok(store) => store.read(provider, name),
            Err(error) => Box::pin(async move { Err(error) }),
        }
    }

    fn write<'a>(
        &'a self,
        provider: CloudProvider,
        name: &'a str,
        bytes: Vec<u8>,
        replaces: Vec<String>,
    ) -> DocumentFuture<'a, ()> {
        match self.store(provider) {
            Ok(store) => store.write(provider, name, bytes, replaces),
            Err(error) => Box::pin(async move { Err(error) }),
        }
    }

    fn disconnect(&self, provider: CloudProvider) -> Result<(), DocumentError> {
        self.store(provider)?.disconnect(provider)
    }
}

/// The queue's `CloudTransport` over any object store, so every shell shares
/// one reading of the copies and one merge-and-write loop.
pub struct DocumentCloud<T> {
    store: T,
    device_name: String,
}

/// What a provider keeps, as one read found it.
#[derive(Default)]
struct Kept {
    document: Option<AutoCommit>,
    /// The tags of the objects `document` was read from; none for the old file.
    tags: Vec<String>,
    fence: Option<Fence>,
    old: bool,
}

/// The old file with its format raised, and the tag of what it replaces.
struct Fence {
    bytes: Vec<u8>,
    replaces: Vec<String>,
}

impl<T: ObjectStore> DocumentCloud<T> {
    pub fn new(store: T, device_name: Option<String>) -> Self {
        // The restore list names the device of each version; an unnamed one
        // by its kind.
        let device_name = device_name
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| device_kind().to_owned());
        Self { store, device_name }
    }

    async fn kept(&self, provider: CloudProvider) -> Result<Kept, DocumentError> {
        let objects = self.objects(provider, CLOUD_FILE_NAME).await?;
        if objects.is_empty() {
            return self.kept_in_old_file(provider).await;
        }
        let mut kept = Kept::default();
        for object in objects {
            join(&mut kept.document, read_document(&object.bytes)?)?;
            kept.tags.push(object.tag);
        }
        Ok(kept)
    }

    /// What a cloud without the document keeps: the old file's records, and
    /// how to close that file unless it is closed already.
    async fn kept_in_old_file(&self, provider: CloudProvider) -> Result<Kept, DocumentError> {
        let objects = self.objects(provider, OLD_FILE_NAME).await?;
        if objects.is_empty() {
            let bytes = OldFile::closed(&self.device_name).fence()?;
            let fence = Some(Fence { bytes, replaces: Vec::new() });
            return Ok(Kept { fence, ..Kept::default() });
        }

        let mut kept = Kept { old: true, ..Kept::default() };
        let mut fenced = false;
        for object in objects {
            let file = OldFile::parse(&object.bytes)?;
            if let Some(found) = file.convert()? {
                join(&mut kept.document, found)?;
            }
            fenced |= file.fenced();
            // An older version stops at any one of several files.
            if kept.fence.is_none() {
                let bytes = file.fence()?;
                kept.fence = Some(Fence {
                    bytes,
                    replaces: vec![object.tag],
                });
            }
        }
        if fenced {
            kept.fence = None;
        }
        Ok(kept)
    }

    async fn objects(
        &self,
        provider: CloudProvider,
        name: &str,
    ) -> Result<Vec<StoredObject>, DocumentError> {
        let objects = self.store.read(provider, name).await?;
        if objects
            .iter()
            .any(|object| object.bytes.len() > MAX_DOCUMENT_BYTES)
        {
            return Err(DocumentError::TooLarge);
        }
        Ok(objects)
    }

    /// Each write is conditional on what was read, and a conflict merges the
    /// newer copy before the next attempt.
    async fn merge_and_write(
        &self,
        provider: CloudProvider,
        mut local: AutoCommit,
        device: &str,
    ) -> Result<AutoCommit, DocumentError> {
        ensure_supported(&local)?;
        for _ in 0..3 {
            let mut kept = self.kept(provider).await?;
            let known = kept.document.as_mut().map(document::version);
            // Each retry starts with the same local edits and only this attempt's cloud copy.
            let mut merged = match kept.document {
                Some(mut copy) => {
                    copy.merge(&mut local).map_err(unreadable)?;
                    copy
                }
                None => local.clone(),
            };
            document::name_device(&mut merged, device, &self.device_name).map_err(unreadable)?;
            if kept.tags.len() == 1 && known == Some(document::version(&mut merged)) {
                return Ok(merged);
            }
            let bytes = merged.save();
            if bytes.len() > MAX_DOCUMENT_BYTES {
                return Err(DocumentError::TooLarge);
            }
            match self.write(provider, bytes, kept.tags, kept.fence).await {
                Ok(()) => return Ok(merged),
                Err(DocumentError::Conflict) => continue,
                Err(error) => return Err(error),
            }
        }
        Err(DocumentError::ConflictExhausted)
    }

    async fn write(
        &self,
        provider: CloudProvider,
        document: Vec<u8>,
        replaces: Vec<String>,
        fence: Option<Fence>,
    ) -> Result<(), DocumentError> {
        // The old file first: an older version must not write to it once
        // its content is in the document.
        if let Some(Fence { bytes, replaces }) = fence {
            self.store
                .write(provider, OLD_FILE_NAME, bytes, replaces)
                .await?;
        }
        self.store
            .write(provider, CLOUD_FILE_NAME, document, replaces)
            .await
    }
}

impl<T: ObjectStore> CloudTransport for DocumentCloud<T> {
    fn disconnect(&self, provider: CloudProvider) -> Result<(), CloudSyncError> {
        Ok(self.store.disconnect(provider)?)
    }

    fn read(&self, provider: CloudProvider) -> CloudFuture<'_, Option<CloudCopy>> {
        Box::pin(async move {
            let kept = self.kept(provider).await?;
            let document = match kept.document {
                // An old file with nothing to convert is still brought up to date.
                None if kept.old => Some(document::new().map_err(unreadable)?),
                document => document,
            };
            Ok(document.map(|document| CloudCopy { document, current: !kept.old }))
        })
    }

    fn push<'a>(
        &'a self,
        provider: CloudProvider,
        document: AutoCommit,
        device: &'a str,
    ) -> CloudFuture<'a, AutoCommit> {
        Box::pin(async move { Ok(self.merge_and_write(provider, document, device).await?) })
    }
}

fn join(held: &mut Option<AutoCommit>, mut other: AutoCommit) -> Result<(), DocumentError> {
    match held {
        Some(held) => {
            held.merge(&mut other).map_err(unreadable)?;
        }
        None => *held = Some(other),
    }
    Ok(())
}

fn read_document(bytes: &[u8]) -> Result<AutoCommit, DocumentError> {
    let doc = AutoCommit::load(bytes).map_err(unreadable)?;
    ensure_supported(&doc)?;
    Ok(doc)
}

fn ensure_supported(doc: &AutoCommit) -> Result<(), DocumentError> {
    match document::format(doc).map_err(unreadable)? {
        found if found > document::FORMAT => Err(DocumentError::NewerFormat { found }),
        document::FORMAT => Ok(()),
        _ => Err(DocumentError::InvalidFormat),
    }
}

/// The JSON envelope older versions keep (`OLD_FILE_NAME`).
struct OldFile(Value);

impl OldFile {
    fn parse(bytes: &[u8]) -> Result<Self, DocumentError> {
        let file: Value = serde_json::from_slice(bytes).map_err(|_| DocumentError::InvalidJson)?;
        let version = file["formatVersion"].as_u64();
        // 3: records name a course the registry knows by its formal id.
        // 1 and 2 name courses by external key.
        if file["format"] != "IsctCompanion" || !version.is_some_and(|v| (1..=3).contains(&v)) {
            return Err(DocumentError::InvalidFormat);
        }
        match file["document"]["schemaVersion"].as_u64() {
            Some(found) if found > CLOSED_SCHEMA => Err(DocumentError::NewerFormat { found }),
            Some(_) => Ok(Self(file)),
            None => Err(DocumentError::InvalidFormat),
        }
    }

    /// The file of a cloud that never had one, with no records: without it an
    /// older version would start its own copy there. It has what version 1.4.3
    /// needs to read the format.
    fn closed(device_name: &str) -> Self {
        let now = app_infra::clock::now().to_rfc3339();
        Self(json!({"format": "IsctCompanion", "formatVersion": 3, "revision": 1,
            "updatedAt": now, "updatedBy": device_name, "document": {}}))
    }

    fn fenced(&self) -> bool {
        self.0["document"][CONVERTED_FROM].is_u64()
    }

    /// The format its records have, whatever it says to older versions.
    fn schema(&self) -> u64 {
        let document = &self.0["document"];
        let own = [CONVERTED_FROM, "schemaVersion"].map(|key| document[key].as_u64());
        own[0].or(own[1]).unwrap_or_default()
    }

    /// Its records, or none of a format before the readable range.
    fn convert(&self) -> Result<Option<AutoCommit>, DocumentError> {
        if self.schema() < MIN_BACKUP_SCHEMA_VERSION {
            return Ok(None);
        }
        let mut copy = self.0["document"].clone();
        copy["schemaVersion"] = self.schema().into();
        parse_import(&copy.to_string()).map_err(unreadable)?;
        old_copy::convert(&copy).map(Some).map_err(unreadable)
    }

    fn fence(&self) -> Result<Vec<u8>, DocumentError> {
        let mut file = self.0.clone();
        file["document"][CONVERTED_FROM] = self.schema().into();
        file["document"]["schemaVersion"] = CLOSED_SCHEMA.into();
        serde_json::to_vec(&file)
            .map_err(|error| DocumentError::failed(ErrorCode::Internal, error.to_string()))
    }
}

/// What a person calls a device of this system.
pub(super) fn device_kind() -> &'static str {
    match std::env::consts::OS {
        "macos" => "Mac",
        "windows" => "Windows",
        "ios" => "iPhone",
        "android" => "Android",
        other => other,
    }
}

pub(super) fn provider_key(provider: CloudProvider) -> &'static str {
    match provider {
        CloudProvider::GoogleDrive => "google-drive",
        CloudProvider::Icloud => "icloud",
    }
}

#[cfg(test)]
#[path = "../tests/jobs__cloud__document.rs"]
mod tests;
