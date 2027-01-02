//! The phones' session: Core with the shell's ports, and the door every call
//! goes through. Opening and closing it have files of their own.
mod closing;
mod opening;

pub use opening::SessionConfig;

use crate::{
    events::{Events, Subscription},
    operation::Operation,
    ports::{DriveAuth, Vault},
    types::ErrorCode,
    SdkError,
};
use app_core::{
    cloud::{google_drive::GoogleDrive, CloudSync},
    ports::CloudServices,
    process::RuntimeTasks,
    store::BackupService,
    Core,
};
use std::{
    collections::HashMap,
    sync::{atomic::AtomicU64, Arc, Mutex, MutexGuard, Weak},
};
use tokio::runtime::{Handle, Runtime};
use tokio_util::sync::CancellationToken;

/// What this build and the shell's ports can do.
#[derive(Clone, Debug, uniffi::Record)]
pub struct Capabilities {
    pub school_browser: bool,
    pub cloud: bool,
    pub ocr: bool,
}

#[derive(uniffi::Object)]
pub struct Session {
    pub(crate) inner: Arc<Inner>,
    runtime: Mutex<RuntimeOwner>,
    #[cfg(any(target_os = "ios", target_os = "android"))]
    pub(crate) campus_job: Mutex<Option<(String, Arc<Operation>)>>,
}

pub(crate) struct Inner {
    pub app_version: String,
    pub core: Arc<Core>,
    pub events: Arc<Events>,
    pub tasks: RuntimeTasks,
    pub handle: Handle,
    gate: Mutex<bool>,
    /// End of the last lifecycle command, reserved on the caller's thread.
    pub(crate) lifecycle_tail: Mutex<Option<tokio::sync::oneshot::Receiver<()>>>,
    pub(crate) next_operation: AtomicU64,
    operations: Mutex<HashMap<u64, Weak<Operation>>>,
    shutdown: tokio::sync::Mutex<bool>,
    pub(crate) closed: CancellationToken,
    pub backup: BackupService,
    /// Always present so imports and restores go through the journal; the
    /// providers only run when the shell installed a `NativeCloud`.
    pub(crate) sync: CloudSync,
    pub(crate) sync_services: CloudServices,
    /// Drive's sign-in, when the shell installed a Drive port.
    pub(crate) drive: Option<DriveAuth>,
    /// Holds the school-login backup's password (`app_core::cloud::CredentialBackup`).
    pub(crate) credential_vault: Vault,
    capabilities: Capabilities,
    browser_shutdown_error: Option<Arc<Mutex<Option<SdkError>>>>,
    /// The Matrix driver every photo and camera scan goes through.
    #[cfg(feature = "ocr")]
    pub matrix: Arc<tool_matrix::MatrixCameraDriver>,
}

struct RuntimeOwner(Option<Runtime>);
impl Drop for RuntimeOwner {
    fn drop(&mut self) {
        if let Some(runtime) = self.0.take() {
            runtime.shutdown_background()
        }
    }
}

impl Inner {
    /// Fails once the session is closed.
    pub(crate) fn check_open(&self) -> Result<(), SdkError> {
        self.hold_open().map(drop)
    }

    /// [`Self::check_open`], and the session does not close while the answer
    /// is held.
    pub(crate) fn hold_open(&self) -> Result<MutexGuard<'_, bool>, SdkError> {
        let closed = self.gate.lock().map_err(|_| SdkError::closed())?;
        if *closed {
            return Err(SdkError::closed());
        }
        Ok(closed)
    }

    /// Keeps `operation` known, so that closing the session can cancel it.
    pub(crate) fn keep_operation(&self, operation: &Arc<Operation>) -> Result<(), SdkError> {
        let mut operations = self.operations.lock().map_err(|_| SdkError::closed())?;
        operations.retain(|_, held| held.strong_count() > 0);
        operations.insert(operation.id, Arc::downgrade(operation));
        Ok(())
    }

    /// The journal and its providers, when the shell installed a cloud store.
    pub(crate) fn cloud(&self) -> Result<(&CloudSync, &CloudServices), SdkError> {
        if self.capabilities.cloud {
            Ok((&self.sync, &self.sync_services))
        } else {
            Err(unavailable("Cloud transport"))
        }
    }

    /// Drive's app-data folder, where the encrypted school-login backup is.
    pub(crate) fn credential_files(&self) -> Result<GoogleDrive<DriveAuth>, SdkError> {
        let drive = self
            .drive
            .clone()
            .ok_or_else(|| unavailable("Google Drive"))?;
        Ok(GoogleDrive::new(drive)?)
    }
}

#[uniffi::export]
impl Session {
    pub fn capabilities(&self) -> Result<Capabilities, SdkError> {
        self.inner.check_open()?;
        Ok(self.inner.capabilities.clone())
    }

    /// Subscribe first, then query; consume queued hints afterward.
    pub fn subscribe(&self) -> Result<Arc<Subscription>, SdkError> {
        let _open = self.inner.hold_open()?;
        self.inner.events.subscribe()
    }
}

pub(crate) fn unavailable(name: &str) -> SdkError {
    SdkError::new(ErrorCode::Unavailable, format!("{name} is not installed"))
}
