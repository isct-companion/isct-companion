//! Shared store and vault fixtures plus Core's downloader wiring.
pub(crate) use app_infra::vault::test_support::MemoryVault;
#[cfg(any(feature = "agent", all(feature = "campus-printer", windows)))]
pub(crate) use app_infra::vault::test_support::NoVault;
#[cfg(feature = "desktop-workspaces")]
use app_local::store::DataStore;
pub(crate) use app_local::test_support::{data, folder, made_folder};
#[cfg(feature = "desktop-workspaces")]
pub(crate) fn course_files(store: &DataStore) -> crate::course_files::CourseFiles {
    let files = crate::course_files::CourseFiles::new(store.clone(), Default::default());
    files.start(store.paths().root().join("files")).unwrap();
    files
}

use crate::events::{CoreEvent, EventError, EventSink};
use app_jobs::cloud::{CloudFuture, CloudProvider, CloudSyncError, CloudTransport, CloudVersion};
use app_local::store::WorkspaceChangeSource;
use app_rules::workspace::changes::WorkspaceChange;
use serde_json::Value;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use tokio::sync::Notify;

pub(crate) enum TestCloud {
    Echo,
    Pending(Arc<Notify>),
    /// A reset may disconnect a provider but must never read or write it.
    Forbidden,
}

impl TestCloud {
    fn answer<T: Send + 'static>(&self, value: Result<T, CloudSyncError>) -> CloudFuture<'_, T> {
        match self {
            Self::Echo => Box::pin(std::future::ready(value)),
            Self::Pending(asked) => {
                asked.notify_one();
                Box::pin(std::future::pending())
            }
            Self::Forbidden => panic!("a reset must not read or write the cloud"),
        }
    }
}

impl CloudTransport for TestCloud {
    fn disconnect(&self, _provider: CloudProvider) -> Result<(), CloudSyncError> {
        Ok(())
    }
    fn read_workspace<'a>(&'a self, _provider: CloudProvider) -> CloudFuture<'a, Option<Value>> {
        self.answer(Ok(None))
    }
    fn merge_and_push<'a>(
        &'a self,
        _provider: CloudProvider,
        document: &'a Value,
        _device: &'a str,
        _kind: app_jobs::cloud::UploadKind,
    ) -> CloudFuture<'a, Value> {
        self.answer(Ok(document.clone()))
    }
    fn versions<'a>(&'a self, _provider: CloudProvider) -> CloudFuture<'a, Vec<CloudVersion>> {
        self.answer(Ok(Vec::new()))
    }
    fn restore_documents<'a>(
        &'a self,
        _provider: CloudProvider,
        _revision: u64,
    ) -> CloudFuture<'a, (Value, Value)> {
        self.answer(Err(CloudSyncError::Document(
            app_jobs::cloud::document::DocumentError::failed(
                app_rules::error::ErrorCode::Network,
                "version missing",
            ),
        )))
    }
}

#[derive(Default)]
pub(crate) struct RecordedEvents {
    events: Mutex<Vec<CoreEvent>>,
    pub(crate) fail: AtomicBool,
}

impl RecordedEvents {
    pub(crate) fn all(&self) -> Vec<(&'static str, Value)> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .map(|event| (event.name(), event.payload()))
            .collect()
    }

    pub(crate) fn named(&self, name: &str) -> Vec<Value> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|e| e.name() == name)
            .map(CoreEvent::payload)
            .collect()
    }

    pub(crate) fn published(&self) -> Vec<(WorkspaceChangeSource, Vec<WorkspaceChange>)> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                CoreEvent::WorkspaceChanged { source, changes, .. } => {
                    Some((*source, changes.clone()))
                }
                _ => None,
            })
            .collect()
    }

    /// A background change can be held for a 250 ms window.
    pub(crate) fn wait(&self, name: &str, count: usize) -> Vec<Value> {
        for _ in 0..200 {
            let events = self.named(name);
            if events.len() >= count {
                return events;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("timed out waiting for {count} {name} events")
    }
}

impl EventSink for RecordedEvents {
    fn emit(&self, event: CoreEvent) -> Result<(), EventError> {
        self.events
            .lock()
            .map_err(|_| EventError::Delivery("recorder unavailable".into()))?
            .push(event);
        if self.fail.load(Ordering::Relaxed) {
            return Err(EventError::Delivery("event channel closed".into()));
        }
        Ok(())
    }
}
