use super::*;
use crate::sync::PlanHints;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use tokio::sync::Notify;

/// A runtime with no engine behind its hints, so nothing reads the
/// network.
fn runtime() -> Arc<CoreRuntime> {
    Arc::new(CoreRuntime::new(PlanHints::detached()))
}

#[tokio::test]
async fn cancelling_the_caller_does_not_detach_runtime_work() {
    let runtime = runtime();
    let started = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let finished = Arc::new(AtomicBool::new(false));
    let caller = {
        let runtime = runtime.clone();
        let started = started.clone();
        let release = release.clone();
        let finished = finished.clone();
        tokio::spawn(async move {
            runtime
                .run(async move {
                    started.notify_one();
                    release.notified().await;
                    finished.store(true, Ordering::Release);
                })
                .await
        })
    };

    started.notified().await;
    caller.abort();
    assert!(caller.await.unwrap_err().is_cancelled());
    let mut shutdown = {
        let runtime = runtime.clone();
        tokio::spawn(async move { runtime.shutdown().await })
    };
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(10), &mut shutdown)
            .await
            .is_err()
    );

    release.notify_one();
    shutdown.await.unwrap();
    assert!(finished.load(Ordering::Acquire));
}

#[tokio::test]
async fn shutdown_is_final_and_idempotent() {
    let runtime = runtime();

    runtime.shutdown().await;
    runtime.shutdown().await;
    runtime.resume().await;

    assert_eq!(
        runtime.run(async { 42 }).await,
        Err(RuntimeTaskError::Stopped)
    );
    runtime.shutdown().await;
}
