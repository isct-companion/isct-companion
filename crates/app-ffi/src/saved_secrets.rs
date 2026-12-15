//! Saved secrets a person shows or copies, behind the phone's own check that
//! its owner is there (Face ID, fingerprint, or the passcode).
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::{
    json::project_input, types::SavedSecret, Operation, OperationResult, SdkError, Session,
};
use app_core::{
    net::BoxFuture,
    saved_secrets::{OwnerCheck, OwnerCheckError, COPIED_SECRET_SECONDS},
};
use std::sync::Arc;

/// How the phone's check ended. Only `Confirmed` lets Core read the secret.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum OwnerCheckAnswer {
    Confirmed,
    Cancelled,
    /// Neither biometrics nor a passcode is set up.
    NoDeviceLock,
    Failed {
        detail: String,
    },
}

#[uniffi::export(rust, foreign)]
#[async_trait::async_trait]
pub trait NativeOwnerCheck: Send + Sync {
    async fn verify(&self) -> Result<OwnerCheckAnswer, SdkError>;
}

struct Port(Arc<dyn NativeOwnerCheck>);

impl OwnerCheck for Port {
    fn verify(&self) -> BoxFuture<'_, Result<(), OwnerCheckError>> {
        Box::pin(async move {
            match self.0.verify().await {
                Ok(OwnerCheckAnswer::Confirmed) => Ok(()),
                Ok(OwnerCheckAnswer::Cancelled) => Err(OwnerCheckError::Cancelled),
                Ok(OwnerCheckAnswer::NoDeviceLock) => Err(OwnerCheckError::NoDeviceLock),
                Ok(OwnerCheckAnswer::Failed { detail }) => Err(OwnerCheckError::Failed(detail)),
                Err(error) => Err(OwnerCheckError::Failed(error.to_string())),
            }
        })
    }
}

/// How long a copied secret may stay on the clipboard.
#[uniffi::export]
pub fn copied_secret_seconds() -> u32 {
    COPIED_SECRET_SECONDS
}

#[uniffi::export]
impl Session {
    pub fn attach_owner_check(&self, port: Arc<dyn NativeOwnerCheck>) -> Result<(), SdkError> {
        let closed = self.inner.gate.lock().map_err(|_| SdkError::Closed)?;
        if *closed {
            return Err(SdkError::Closed);
        }
        self.inner.core.attach_owner_check(Arc::new(Port(port)));
        Ok(())
    }

    /// The saved secret in plain text (`Text`), once `NativeOwnerCheck`
    /// confirmed the person. A closed prompt fails with `Cancelled`.
    pub fn read_saved_secret(&self, secret: SavedSecret) -> Result<Arc<Operation>, SdkError> {
        self.start(false, move |i, _| async move {
            Ok(OperationResult::Text {
                value: i.core.read_saved_secret(project_input(secret)?).await?,
            })
        })
    }
}
