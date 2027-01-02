//! How the phones run work in Core. Core owns what it admits: the work ends
//! even when its caller stops waiting, and closing the session waits for it.
//!
//! A method answers its own type and Core's work outlives the wait
//! ([`Session::run`]). Work a shell names or cancels is an [`Operation`].
use crate::{session::Inner, types::ErrorCode, SdkError, Session};
use futures_util::FutureExt;
use std::{
    future::Future,
    panic::AssertUnwindSafe,
    sync::{atomic::Ordering, Arc},
};
use tokio::sync::{oneshot, watch};
use tokio_util::sync::CancellationToken;

/// What an [`Operation`] ended with.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum OperationResult {
    /// A photo's cells, in row order.
    Recognitions {
        cells: Vec<crate::MatrixCell>,
    },
    CampusPrint {
        report: crate::CampusPrintReport,
    },
    /// Whether everything due got done before the time ran out.
    BackgroundOpportunity {
        finished: bool,
    },
}

#[derive(Clone, Debug, uniffi::Enum)]
pub enum OperationStatus {
    Pending,
    Completed { result: OperationResult },
    Failed { error: SdkError },
}

/// Work with an identity: events name it, or the shell can cancel it.
#[derive(uniffi::Object)]
pub struct Operation {
    pub(crate) id: u64,
    pub(crate) receiver: watch::Receiver<Option<Result<OperationResult, SdkError>>>,
    pub(crate) cancellation: CancellationToken,
    detached: CancellationToken,
    pub(crate) cancellable: bool,
}

#[uniffi::export]
impl Operation {
    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn status(&self) -> Result<OperationStatus, SdkError> {
        Ok(match self.receiver.borrow().as_ref() {
            None => OperationStatus::Pending,
            Some(Ok(value)) => OperationStatus::Completed { result: value.clone() },
            Some(Err(error)) => OperationStatus::Failed { error: error.clone() },
        })
    }

    /// Releases this operation's waiters; the work goes on.
    pub fn detach(&self) -> Result<(), SdkError> {
        self.detached.cancel();
        Ok(())
    }

    /// Asks the work to stop. False when it has ended, or is of a kind that
    /// always finishes.
    pub fn cancel(&self) -> Result<bool, SdkError> {
        if !self.cancellable || self.receiver.borrow().is_some() {
            return Ok(false);
        }
        self.cancellation.cancel();
        Ok(true)
    }

    pub async fn await_result(&self) -> Result<OperationResult, SdkError> {
        let mut receiver = self.receiver.clone();
        loop {
            if let Some(result) = receiver.borrow_and_update().clone() {
                return result;
            }
            tokio::select! {
                biased;
                changed = receiver.changed() => changed.map_err(|_| stopped_without_a_result())?,
                _ = self.detached.cancelled() => return Err(SdkError::new(
                    ErrorCode::Cancelled,
                    "The operation was cancelled.",
                )),
            }
        }
    }
}

impl Session {
    /// Runs `work` and answers its result. Dropping the wait leaves the work
    /// running.
    pub(crate) async fn run<T, F, Fut>(&self, work: F) -> Result<T, SdkError>
    where
        T: Send + 'static,
        F: FnOnce(Arc<Inner>) -> Fut + Send + 'static,
        Fut: Future<Output = Result<T, SdkError>> + Send + 'static,
    {
        let (answer, result) = oneshot::channel();
        self.admit(work, |ended| {
            // The caller may be gone.
            let _ = answer.send(ended);
        })?;
        result.await.map_err(|_| stopped_without_a_result())?
    }

    /// [`Self::run`] for work that blocks its thread: the store, the vault.
    pub(crate) async fn run_blocking<T, F>(&self, work: F) -> Result<T, SdkError>
    where
        T: Send + 'static,
        F: FnOnce(Arc<Inner>) -> Result<T, SdkError> + Send + 'static,
    {
        self.run(move |inner| on_a_blocking_thread(move || work(inner)))
            .await
    }

    /// Queue a lifecycle command before spawning it. A lock taken inside
    /// the task would order commands by their first poll, not their arrival.
    pub(crate) fn queue_lifecycle<F, Fut>(&self, work: F) -> Result<(), SdkError>
    where
        F: FnOnce(Arc<Inner>) -> Fut + Send + 'static,
        Fut: Future<Output = Result<(), SdkError>> + Send + 'static,
    {
        let mut tail = self
            .inner
            .lifecycle_tail
            .lock()
            .map_err(|_| SdkError::closed())?;
        let previous = tail.take();
        let (finished, next) = oneshot::channel();
        self.admit(
            move |inner| async move {
                if let Some(previous) = previous {
                    let _ = previous.await;
                }
                inner.check_open()?;
                work(inner).await
            },
            move |_| {
                // An error or panic also releases the next command.
                let _ = finished.send(());
            },
        )?;
        *tail = Some(next);
        Ok(())
    }

    /// Starts `work` under an id of its own.
    pub(crate) fn start<F, Fut>(
        &self,
        cancellable: bool,
        work: F,
    ) -> Result<Arc<Operation>, SdkError>
    where
        F: FnOnce(Arc<Inner>, u64, CancellationToken) -> Fut + Send + 'static,
        Fut: Future<Output = Result<OperationResult, SdkError>> + Send + 'static,
    {
        let id = self.inner.next_operation.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = watch::channel(None);
        let operation = Arc::new(Operation {
            id,
            receiver,
            cancellation: CancellationToken::new(),
            detached: CancellationToken::new(),
            cancellable,
        });
        self.inner.keep_operation(&operation)?;

        let cancel = operation.cancellation.clone();
        self.admit(
            move |inner| work(inner, id, cancel),
            move |ended| {
                sender.send_replace(Some(ended));
            },
        )?;
        Ok(operation)
    }

    /// Takes `work` on unless the session is closed, and tells `done` how it
    /// ended, a panic included.
    fn admit<T, F, Fut>(
        &self,
        work: F,
        done: impl FnOnce(Result<T, SdkError>) + Send + 'static,
    ) -> Result<(), SdkError>
    where
        T: Send + 'static,
        F: FnOnce(Arc<Inner>) -> Fut + Send + 'static,
        Fut: Future<Output = Result<T, SdkError>> + Send + 'static,
    {
        let _open = self.inner.hold_open()?;
        let inner = self.inner.clone();
        let owned = async move {
            let ended = AssertUnwindSafe(async move { work(inner).await })
                .catch_unwind()
                .await;
            done(ended.unwrap_or_else(|_| {
                Err(SdkError::new(
                    ErrorCode::Internal,
                    "Owned operation unwound; query again before retrying",
                ))
            }));
        };

        if !self.inner.tasks.spawn_on(&self.inner.handle, owned) {
            return Err(SdkError::closed());
        }
        Ok(())
    }
}

pub(crate) async fn on_a_blocking_thread<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, SdkError> + Send + 'static,
) -> Result<T, SdkError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(app_core::process::RuntimeTaskError::from)?
}

fn stopped_without_a_result() -> SdkError {
    SdkError::new(ErrorCode::Internal, "Operation owner stopped without a result")
}
