//! What a shell hands cloud sync: how a cloud is reached and signed in to, the
//! device's backup, and who hears of a change.
use super::{
    error::CloudSyncError,
    state::{CloudProvider, SyncState},
};
use app_local::backup::BackupService;
use automerge::AutoCommit;
use std::{future::Future, pin::Pin, sync::Arc};

#[derive(Clone)]
pub struct CloudServices {
    pub backup: BackupService,
    pub transport: Arc<dyn CloudTransport>,
    pub events: Arc<dyn Fn(SyncState) + Send + Sync>,
}

/// The copy of the person's document a cloud keeps.
pub struct CloudCopy {
    pub document: AutoCommit,
    /// Whether the cloud keeps it as this version writes it; otherwise a push
    /// brings it there.
    pub current: bool,
}

pub trait CloudTransport: Send + Sync {
    fn disconnect(&self, provider: CloudProvider) -> Result<(), CloudSyncError>;
    fn read(&self, provider: CloudProvider) -> CloudFuture<'_, Option<CloudCopy>>;
    /// Merges `document`, whose last edits are of the device `device`, with
    /// what the cloud keeps, and answers with what it keeps then.
    fn push<'a>(
        &'a self,
        provider: CloudProvider,
        document: AutoCommit,
        device: &'a str,
    ) -> CloudFuture<'a, AutoCommit>;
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
