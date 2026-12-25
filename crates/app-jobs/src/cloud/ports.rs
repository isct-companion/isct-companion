//! What a shell hands cloud sync: how a cloud is reached and signed in to, the
//! device's backup, and who hears of a change.
use super::{
    error::CloudSyncError,
    state::{CloudProvider, CloudVersion, SyncState},
};
use app_local::backup::BackupService;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{future::Future, pin::Pin, sync::Arc};

#[derive(Clone)]
pub struct CloudServices {
    pub backup: BackupService,
    pub transport: Arc<dyn CloudTransport>,
    pub events: Arc<dyn Fn(SyncState) + Send + Sync>,
}

/// A restore must keep the copy it replaces so the person can undo it.
#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum UploadKind {
    #[default]
    Sync,
    Restore,
}

pub trait CloudTransport: Send + Sync {
    fn disconnect(&self, provider: CloudProvider) -> Result<(), CloudSyncError>;
    fn read_workspace<'a>(&'a self, provider: CloudProvider) -> CloudFuture<'a, Option<Value>>;
    fn merge_and_push<'a>(
        &'a self,
        provider: CloudProvider,
        document: &'a Value,
        device: &'a str,
        kind: UploadKind,
    ) -> CloudFuture<'a, Value>;
    fn versions<'a>(&'a self, provider: CloudProvider) -> CloudFuture<'a, Vec<CloudVersion>>;
    /// The selected version and current records from the same provider read.
    fn restore_documents<'a>(
        &'a self,
        provider: CloudProvider,
        revision: u64,
    ) -> CloudFuture<'a, (Value, Value)>;
}

/// Signs this device in to Drive through the desktop browser, iOS web
/// session or Android account prompt.
pub trait CloudSignIn: Send + Sync {
    /// Whether a sign-in is saved; never shows UI.
    fn signed_in(&self) -> Result<bool, CloudSyncError>;
    /// Fails with [`CloudSyncError::Cancelled`] when the person closes it.
    fn sign_in(&self) -> CloudFuture<'_, ()>;
}

pub type CloudFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, CloudSyncError>> + Send + 'a>>;
