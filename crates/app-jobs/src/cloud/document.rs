//! Cloud workspace envelope, history, and optimistic merge ownership.

use super::{CloudFuture, CloudProvider, CloudSyncError, CloudTransport, CloudVersion, UploadKind};
use app_rules::{
    error::{Coded, CoreFailure, ErrorCode},
    merge::cloud,
    workspace::{
        backup::{BACKUP_SCHEMA_VERSION, MIN_BACKUP_SCHEMA_VERSION},
        retention,
    },
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::{future::Future, pin::Pin};

const CLOUD_FORMAT: &str = "IsctCompanion";
/// 3: records name a course the registry knows by its formal id
/// (`approach/course-internal-id`); copies of 1 and 2, which
/// name courses by external key, are read and written back as 3. An app of
/// format 2 refuses a copy of 3 before it would write.
const CLOUD_FORMAT_VERSION: u64 = 3;
/// Every provider stores the workspace envelope under this one name.
pub const CLOUD_FILE_NAME: &str = "IsctCompanion.json";
const HISTORY_WINDOW: chrono::Duration = chrono::Duration::minutes(5);
pub(crate) const MAX_DOCUMENT_BYTES: usize = 25 * 1024 * 1024;
/// Where Apple devices keep the workspace: one record in this container's
/// private database, its envelope in an asset field. The Mac and iOS apps must
/// both use these, so they are named once here.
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
    /// A copy a newer build wrote, in a backup format this build neither
    /// reads nor overwrites.
    #[error("The cloud copy uses backup format {found}.")]
    NewerFormat { found: u64 },
    #[error("Cloud copy changed; retrying sync.")]
    Conflict,
    #[error("Cloud copy keeps changing; sync will retry automatically.")]
    ConflictExhausted,
    #[error("Cloud workspace revision is exhausted.")]
    RevisionExhausted,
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
            Self::InvalidJson
            | Self::InvalidFormat
            | Self::NewerFormat { .. }
            | Self::RevisionExhausted => ErrorCode::CloudFormat,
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

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudWorkspaceFile {
    pub format: String,
    pub(crate) format_version: u64,
    pub revision: u64,
    #[serde(default)]
    pub version: String,
    pub(crate) updated_at: String,
    pub(crate) updated_by: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_name: Option<String>,
    #[serde(skip)]
    pub siblings: Vec<Value>,
    /// Drive IDs in read order. A write may clean up only the copies it merged.
    #[serde(skip)]
    pub(super) drive_files: Vec<super::google_drive::DriveFile>,
    #[serde(skip)]
    tag: Option<String>,
    pub document: Value,
    /// The first overwrite in the current group, shared by all writers.
    /// Missing on older files and after an explicit restore.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    history_started_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub previous: Vec<CloudWorkspaceFile>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) checkpoints: Vec<CloudWorkspaceFile>,
}

fn older_document(document: &Value) -> bool {
    document["schemaVersion"]
        .as_u64()
        .is_some_and(|found| found < MIN_BACKUP_SCHEMA_VERSION)
}

impl CloudWorkspaceFile {
    /// An earlier format outside the supported migration range. The existing
    /// replacement policy still applies to those copies.
    pub(crate) fn outdated(&self) -> bool {
        older_document(&self.document)
    }

    fn current_documents(&self) -> impl Iterator<Item = &Value> {
        std::iter::once(&self.document)
            .chain(&self.siblings)
            .filter(|doc| {
                doc["schemaVersion"].as_u64().is_some_and(|schema| {
                    (MIN_BACKUP_SCHEMA_VERSION..=BACKUP_SCHEMA_VERSION).contains(&schema)
                })
            })
    }

    fn merged_document(&self) -> Option<Value> {
        let mut copies = self.current_documents();
        let first = copies.next()?.clone();
        Some(copies.fold(first, |a, b| cloud::merge(&a, b)))
    }

    fn history(&self) -> impl Iterator<Item = &Self> {
        self.previous.iter().chain(&self.checkpoints)
    }

    pub(crate) fn version_document(&self, revision: u64) -> Option<&Value> {
        self.history()
            .find(|old| old.revision == revision)
            .map(|old| &old.document)
    }
}

pub trait WorkspaceTransport: Send + Sync {
    fn read<'a>(
        &'a self,
        provider: CloudProvider,
    ) -> DocumentFuture<'a, Option<CloudWorkspaceFile>>;

    fn write<'a>(
        &'a self,
        provider: CloudProvider,
        file: &'a CloudWorkspaceFile,
        expected: Option<&'a CloudWorkspaceFile>,
    ) -> DocumentFuture<'a, ()>;

    fn disconnect(&self, provider: CloudProvider) -> Result<(), DocumentError>;
}

/// One `WorkspaceTransport` over a separate store per provider, for a shell
/// that has several (CloudKit and Drive on Apple devices).
#[derive(Default)]
pub struct Providers(Vec<(CloudProvider, Box<dyn WorkspaceTransport>)>);

impl Providers {
    pub fn with(
        mut self,
        provider: CloudProvider,
        store: impl WorkspaceTransport + 'static,
    ) -> Self {
        self.0.push((provider, Box::new(store)));
        self
    }

    fn store(&self, provider: CloudProvider) -> Result<&dyn WorkspaceTransport, DocumentError> {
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

impl WorkspaceTransport for Providers {
    fn read<'a>(
        &'a self,
        provider: CloudProvider,
    ) -> DocumentFuture<'a, Option<CloudWorkspaceFile>> {
        match self.store(provider) {
            Ok(store) => store.read(provider),
            Err(error) => Box::pin(async move { Err(error) }),
        }
    }

    fn write<'a>(
        &'a self,
        provider: CloudProvider,
        file: &'a CloudWorkspaceFile,
        expected: Option<&'a CloudWorkspaceFile>,
    ) -> DocumentFuture<'a, ()> {
        match self.store(provider) {
            Ok(store) => store.write(provider, file, expected),
            Err(error) => Box::pin(async move { Err(error) }),
        }
    }

    fn disconnect(&self, provider: CloudProvider) -> Result<(), DocumentError> {
        self.store(provider)?.disconnect(provider)
    }
}

/// The queue's `CloudTransport` over any workspace transport, so every shell
/// shares one envelope parse, history listing and merge-and-push loop.
pub struct DocumentCloud<T> {
    transport: T,
    device_name: Option<String>,
}

impl<T: WorkspaceTransport> DocumentCloud<T> {
    pub fn new(transport: T, device_name: Option<String>) -> Self {
        Self {
            transport,
            device_name,
        }
    }

    #[cfg(test)]
    fn transport(&self) -> &T {
        &self.transport
    }
}

impl<T: WorkspaceTransport> CloudTransport for DocumentCloud<T> {
    fn disconnect(&self, provider: CloudProvider) -> Result<(), CloudSyncError> {
        Ok(self.transport.disconnect(provider)?)
    }

    fn read_workspace<'a>(&'a self, provider: CloudProvider) -> CloudFuture<'a, Option<Value>> {
        Box::pin(async move {
            let file = self.transport.read(provider).await?;
            if file
                .as_ref()
                .is_some_and(|file| file.outdated() || file.siblings.iter().any(older_document))
            {
                return Err(CloudSyncError::OlderFormat);
            }
            Ok(file.and_then(|file| {
                let mut document = file.merged_document()?;
                // The queue applies a readable older copy locally before it
                // exports and conditionally pushes the upgraded records.
                if let Some(schema) = file
                    .current_documents()
                    .filter_map(|copy| copy["schemaVersion"].as_u64())
                    .min()
                {
                    document["schemaVersion"] = schema.into();
                }
                Some(document)
            }))
        })
    }

    /// Re-read before committing: another device may have written since the
    /// multi-provider pull phase. Conditional writes retain that guarantee.
    fn merge_and_push<'a>(
        &'a self,
        provider: CloudProvider,
        document: &'a Value,
        device: &'a str,
        kind: UploadKind,
    ) -> CloudFuture<'a, Value> {
        Box::pin(async move {
            // Version lists name the writer; an unnamed device by its kind.
            let device_name = self
                .device_name
                .clone()
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| device_kind(std::env::consts::OS).to_owned());
            Ok(merge_and_push(
                &self.transport,
                provider,
                document,
                device,
                Some(&device_name),
                kind,
            )
            .await?)
        })
    }

    fn versions<'a>(&'a self, provider: CloudProvider) -> CloudFuture<'a, Vec<CloudVersion>> {
        Box::pin(async move {
            Ok(self
                .transport
                .read(provider)
                .await?
                .map(|file| versions(provider, &file))
                .unwrap_or_default())
        })
    }

    fn restore_documents<'a>(
        &'a self,
        provider: CloudProvider,
        revision: u64,
    ) -> CloudFuture<'a, (Value, Value)> {
        Box::pin(async move {
            let file = self
                .transport
                .read(provider)
                .await?
                .ok_or(DocumentError::VersionMissing)?;
            let selected = file
                .version_document(revision)
                .ok_or(DocumentError::VersionMissing)?;
            Ok((
                selected.clone(),
                file.merged_document().ok_or(CloudSyncError::OlderFormat)?,
            ))
        })
    }
}

/// The stored workspace object and the provider's opaque change tag for it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StoredObject {
    pub bytes: Vec<u8>,
    pub tag: String,
}

/// A provider that keeps the workspace as one object with a change tag (a
/// CloudKit record's change tag, for example). Implementations move bytes
/// only; parsing, size limits and revision checks stay in `TaggedWorkspace`.
pub trait ObjectStore: Send + Sync {
    fn read<'a>(&'a self, provider: CloudProvider) -> DocumentFuture<'a, Option<StoredObject>>;

    /// `expected` is the tag of the object last read, or `None` when none
    /// existed. Return `DocumentError::Conflict` if the stored object differs.
    fn write<'a>(
        &'a self,
        provider: CloudProvider,
        bytes: Vec<u8>,
        expected: Option<String>,
    ) -> DocumentFuture<'a, ()>;

    fn disconnect(&self, provider: CloudProvider) -> Result<(), DocumentError>;
}

/// Adapts an `ObjectStore` to envelope revisions: a write is conditional on
/// the change tag that was read together with the expected revision.
pub struct TaggedWorkspace<S> {
    store: S,
}

impl<S: ObjectStore> TaggedWorkspace<S> {
    pub fn new(store: S) -> Self {
        Self { store }
    }

    #[cfg(test)]
    fn store(&self) -> &S {
        &self.store
    }
}

impl<S: ObjectStore> WorkspaceTransport for TaggedWorkspace<S> {
    fn read<'a>(
        &'a self,
        provider: CloudProvider,
    ) -> DocumentFuture<'a, Option<CloudWorkspaceFile>> {
        Box::pin(async move {
            let Some(object) = self.store.read(provider).await? else {
                return Ok(None);
            };
            if object.bytes.len() > MAX_DOCUMENT_BYTES {
                return Err(DocumentError::TooLarge);
            }
            let mut file = parse_cloud_workspace(&object.bytes)?;
            file.tag = Some(object.tag);
            Ok(Some(file))
        })
    }

    fn write<'a>(
        &'a self,
        provider: CloudProvider,
        file: &'a CloudWorkspaceFile,
        expected: Option<&'a CloudWorkspaceFile>,
    ) -> DocumentFuture<'a, ()> {
        Box::pin(async move {
            let tag = expected
                .map(|read| read.tag.clone().ok_or(DocumentError::Conflict))
                .transpose()?;
            self.store
                .write(provider, workspace_bytes(file)?, tag)
                .await
        })
    }

    fn disconnect(&self, provider: CloudProvider) -> Result<(), DocumentError> {
        self.store.disconnect(provider)
    }
}

/// The envelope as every provider stores it, within the size limit.
pub(super) fn workspace_bytes(file: &CloudWorkspaceFile) -> Result<Vec<u8>, DocumentError> {
    let bytes = serde_json::to_vec(file)
        .map_err(|error| DocumentError::failed(ErrorCode::Internal, error.to_string()))?;
    if bytes.len() > MAX_DOCUMENT_BYTES {
        return Err(DocumentError::TooLarge);
    }
    Ok(bytes)
}

pub(crate) fn parse_cloud_workspace(bytes: &[u8]) -> Result<CloudWorkspaceFile, DocumentError> {
    let file: CloudWorkspaceFile =
        serde_json::from_slice(bytes).map_err(|_| DocumentError::InvalidJson)?;
    if file.format != CLOUD_FORMAT
        || !(1..=CLOUD_FORMAT_VERSION).contains(&file.format_version)
        || file.revision == 0
        || file.updated_by.trim().is_empty()
        || chrono::DateTime::parse_from_rfc3339(&file.updated_at).is_err()
    {
        return Err(DocumentError::InvalidFormat);
    }
    validate_workspace_document(&file.document)?;
    Ok(file)
}

pub(crate) fn versions(provider: CloudProvider, file: &CloudWorkspaceFile) -> Vec<CloudVersion> {
    let mut seen = std::collections::BTreeSet::new();
    file.history()
        .filter(|old| seen.insert(old.revision))
        .map(|old| CloudVersion {
            id: format!("{}:{}", provider_key(provider), old.revision),
            provider,
            version: cloud::version(&old.document).unwrap_or_default(),
            saved_at: old.updated_at.clone(),
            device: old
                .device_name
                .clone()
                .unwrap_or_else(|| old.updated_by.clone()),
        })
        .collect()
}

/// What a person calls a device with this `std::env::consts::OS`.
fn device_kind(os: &str) -> &str {
    match os {
        "macos" => "Mac",
        "windows" => "Windows",
        "ios" => "iPhone",
        "android" => "Android",
        other => other,
    }
}

/// How the restore list names the device that saved a version. Earlier
/// builds labelled an unnamed device `<os> · <start of its id>`, which reads
/// as a code; those show as the device's kind.
pub(crate) fn device_label(device: &str) -> String {
    match device.split_once(" · ") {
        Some((os, id))
            if matches!(os, "macos" | "windows" | "ios" | "android")
                && !id.is_empty()
                && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-') =>
        {
            device_kind(os).to_owned()
        }
        _ => device.to_owned(),
    }
}

/// Re-read before committing so a conditional-write conflict always merges
/// the newest remote records before the next attempt.
pub(crate) async fn merge_and_push<T: WorkspaceTransport + ?Sized>(
    transport: &T,
    provider: CloudProvider,
    document: &Value,
    device: &str,
    device_name: Option<&str>,
    kind: UploadKind,
) -> Result<Value, DocumentError> {
    for _ in 0..3 {
        let remote = transport.read(provider).await?;
        // A copy from another workspace is joined, not rejected: the merge
        // keeps both sides' records under the older workspace id.
        let merged = remote
            .iter()
            .flat_map(CloudWorkspaceFile::current_documents)
            .fold(document.clone(), |a, b| cloud::merge(&a, b));
        if remote.as_ref().is_some_and(|remote| {
            remote.format_version == CLOUD_FORMAT_VERSION
                && remote.document["schemaVersion"].as_u64() == Some(BACKUP_SCHEMA_VERSION)
                && remote.siblings.is_empty()
                && workspace_contents_equal(&remote.document, &merged)
        }) {
            return Ok(merged);
        }
        let file = make_workspace_file(
            merged.clone(),
            device,
            device_name,
            remote.as_ref(),
            kind,
            app_infra::clock::now(),
        )?;
        match transport.write(provider, &file, remote.as_ref()).await {
            Ok(()) => return Ok(merged),
            Err(DocumentError::Conflict) => continue,
            Err(error) => return Err(error),
        }
    }
    Err(DocumentError::ConflictExhausted)
}

fn validate_workspace_document(document: &Value) -> Result<(), DocumentError> {
    match document["schemaVersion"].as_u64() {
        Some(found) if found > app_rules::workspace::backup::BACKUP_SCHEMA_VERSION => {
            return Err(DocumentError::NewerFormat { found })
        }
        // Only formats below the readable range use the replacement policy.
        Some(found) if found < MIN_BACKUP_SCHEMA_VERSION => return Ok(()),
        _ => {}
    }
    if app_rules::workspace::backup::parse_import(&document.to_string()).is_err() {
        return Err(DocumentError::InvalidFormat);
    }
    Ok(())
}

fn make_workspace_file(
    document: Value,
    device: &str,
    device_name: Option<&str>,
    remote: Option<&CloudWorkspaceFile>,
    kind: UploadKind,
    now: DateTime<Utc>,
) -> Result<CloudWorkspaceFile, DocumentError> {
    let revision = remote
        .map(|remote| {
            remote
                .revision
                .checked_add(1)
                .ok_or(DocumentError::RevisionExhausted)
        })
        .transpose()?
        .unwrap_or(1);
    let mut file = CloudWorkspaceFile {
        format: CLOUD_FORMAT.into(),
        format_version: CLOUD_FORMAT_VERSION,
        revision,
        version: cloud::version(&document).unwrap_or_default(),
        updated_at: now.to_rfc3339(),
        updated_by: device.into(),
        device_name: device_name.map(str::to_owned),
        siblings: Vec::new(),
        drive_files: Vec::new(),
        tag: None,
        document,
        history_started_at: None,
        previous: Vec::new(),
        checkpoints: Vec::new(),
    };
    if let Some(current) = remote.filter(|file| !file.outdated()) {
        file.rotate_history(current, kind, now);
    }
    // Drop the oldest history first, keeping the latest recovery point.
    while file.previous.len() > 1
        && serde_json::to_vec(&file).map_or(0, |bytes| bytes.len()) > MAX_DOCUMENT_BYTES
    {
        file.previous.pop();
    }
    Ok(file)
}

impl CloudWorkspaceFile {
    /// Every write updates the head. Within a fixed window the recovery
    /// point is the state before the first edit, even across devices.
    fn rotate_history(&mut self, current: &Self, kind: UploadKind, now: DateTime<Utc>) {
        let mut history = current
            .history()
            .filter(|old| old.revision < current.revision)
            .collect::<Vec<_>>();
        history.sort_by_key(|old| std::cmp::Reverse(old.revision));
        history.dedup_by_key(|old| old.revision);

        let ordinary = kind == UploadKind::Sync
            && current.format_version == self.format_version
            && current.document["schemaVersion"] == self.document["schemaVersion"]
            && current.siblings.is_empty();
        // When clocks disagree or a provider has no recovery point yet,
        // keep the head we are about to replace.
        let continuing = ordinary
            && !history.is_empty()
            && current.history_started_at.is_some_and(|start| {
                now - start < HISTORY_WINDOW
                    && current
                        .updated_at
                        .parse::<DateTime<Utc>>()
                        .is_ok_and(|last| start <= last && last <= now)
            });
        self.history_started_at = if continuing {
            current.history_started_at
        } else {
            ordinary.then_some(now)
        };
        if !continuing {
            history.insert(0, current);
        }
        // Apply retention only to recovery points, after grouping writes.
        let expired = retention::expired(history.iter().map(|old| old.updated_at.as_str()), now);
        self.previous = history
            .into_iter()
            .enumerate()
            .filter(|(index, _)| expired.binary_search(index).is_err())
            .map(|(_, old)| flatten_history(old))
            .collect();
    }
}

fn flatten_history(old: &CloudWorkspaceFile) -> CloudWorkspaceFile {
    let mut old = old.clone();
    old.history_started_at = None;
    old.previous.clear();
    old.checkpoints.clear();
    old
}

pub(crate) fn workspace_contents_equal(left: &Value, right: &Value) -> bool {
    matches!(
        (cloud::version(left), cloud::version(right)),
        (Ok(left), Ok(right)) if left == right
    )
}

fn provider_key(provider: CloudProvider) -> &'static str {
    match provider {
        CloudProvider::GoogleDrive => "google-drive",
        CloudProvider::Icloud => "icloud",
    }
}

#[cfg(test)]
#[path = "../tests/jobs__cloud__document.rs"]
mod tests;
