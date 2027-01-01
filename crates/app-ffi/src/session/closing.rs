//! Closing the session: what is running ends first, and a shell that gives up
//! waiting does not stop it.
use super::{Inner, RuntimeOwner, Session};
use crate::{types::ErrorCode, SdkError};
use app_core::process::RuntimeTaskError;
use std::{sync::Weak, time::Duration};

impl Inner {
    fn native_close_result(&self) -> Result<(), SdkError> {
        if let Some(error) = &self.browser_shutdown_error {
            if let Some(error) = error.lock().map_err(|_| SdkError::closed())?.clone() {
                return Err(error);
            }
        }
        Ok(())
    }

    /// Takes no more work, and waits for the work it took.
    async fn close(&self) -> Result<(), SdkError> {
        let mut done = self.shutdown.lock().await;
        if *done {
            return self.native_close_result();
        }
        *self.gate.lock().map_err(|_| SdkError::closed())? = true;
        self.tasks.close();
        self.closed.cancel();
        #[cfg(not(feature = "demo"))]
        self.core.cancel_exam_share();
        if let Ok(operations) = self.operations.lock() {
            for operation in operations.values().filter_map(Weak::upgrade) {
                if operation.cancellable {
                    operation.cancellation.cancel()
                }
            }
        }
        self.core.shutdown().await;
        self.tasks.wait().await;
        self.events.close();
        *done = true;
        self.native_close_result()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let Ok(owner) = self.runtime.get_mut() else {
            return;
        };
        let Some(runtime) = owner.0.take() else {
            return;
        };
        let inner = self.inner.clone();
        // A foreign finalizer must not block or drop a Tokio runtime on a UI thread.
        let owner = RuntimeOwner(Some(runtime));
        let _ = std::thread::Builder::new()
            .name("app-core-close".into())
            .spawn(move || {
                if let Some(runtime) = owner.0.as_ref() {
                    let _ = runtime.block_on(inner.close());
                }
            });
    }
}

impl Session {
    pub(crate) async fn shutdown_with_timeout(&self, limit: Duration) -> Result<(), SdkError> {
        let inner = self.inner.clone();
        let drain = self.inner.handle.spawn(async move { inner.close().await });
        // Expiry detaches only this wait. The runtime still owns the drain and
        // every admitted commit, and callers may wait for shutdown again.
        self.inner
            .handle
            .spawn(async move {
                tokio::time::timeout(limit, drain)
                    .await
                    .map_err(|_| {
                        SdkError::new(
                            ErrorCode::Timeout,
                            "Shutdown is still draining owned work; retry shutdown to wait again",
                        )
                    })?
                    .map_err(RuntimeTaskError::from)?
            })
            .await
            .map_err(RuntimeTaskError::from)?
    }
}

#[uniffi::export]
impl Session {
    /// Closes the session and waits for the work it owns, up to 15 seconds.
    pub async fn shutdown(&self) -> Result<(), SdkError> {
        self.shutdown_with_timeout(Duration::from_secs(15)).await
    }
}
