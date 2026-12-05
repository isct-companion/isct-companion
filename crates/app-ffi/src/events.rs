use crate::{JsonValue, SdkError};
use app_core::{
    events::CoreEvent,
    ports::{EventError, EventSink},
};
use std::sync::{Arc, Mutex};
use tokio::sync::{broadcast, Mutex as AsyncMutex};
use tokio_util::sync::CancellationToken;

#[derive(Clone, Debug, uniffi::Record)]
pub struct Event {
    pub sequence: u64,
    pub name: String,
    pub payload: JsonValue,
}
#[derive(Clone, Debug, uniffi::Enum)]
pub enum StreamUpdate {
    Event { event: Event },
    SnapshotRequired { missed: u64 },
    Due,
}
pub(crate) struct Events {
    sequence: Mutex<u64>,
    sender: broadcast::Sender<StreamUpdate>,
    closed: CancellationToken,
}
impl Events {
    pub(crate) fn new() -> Arc<Self> {
        let (sender, _) = broadcast::channel(128);
        Arc::new(Self {
            sequence: Mutex::new(0),
            sender,
            closed: CancellationToken::new(),
        })
    }
    pub(crate) fn publish(&self, name: &str, value: serde_json::Value) -> Result<(), SdkError> {
        let mut sequence = self.sequence.lock().map_err(|_| SdkError::Closed)?;
        if self.closed.is_cancelled() {
            return Err(SdkError::Closed);
        }
        *sequence = sequence.checked_add(1).ok_or(SdkError::Closed)?;
        let _ = self.sender.send(StreamUpdate::Event {
            event: Event {
                sequence: *sequence,
                name: name.into(),
                payload: JsonValue(value),
            },
        });
        Ok(())
    }
    pub(crate) fn subscribe(&self) -> Result<Arc<Subscription>, SdkError> {
        let _sequence = self.sequence.lock().map_err(|_| SdkError::Closed)?;
        if self.closed.is_cancelled() {
            return Err(SdkError::Closed);
        }
        Ok(Arc::new(Subscription {
            deadline: None,
            receiver: AsyncMutex::new(self.sender.subscribe()),
            closed: self.closed.child_token(),
        }))
    }
    pub(crate) fn subscribe_deadline(
        &self,
        core: &app_core::Core,
        deadline: app_core::plan::Deadline,
        foreground_only: bool,
    ) -> Arc<Subscription> {
        let (send, receiver) = broadcast::channel(1);
        let registration = core.subscribe_deadline(deadline, foreground_only, move || {
            let _ = send.send(StreamUpdate::Due);
        });
        Arc::new(Subscription {
            receiver: AsyncMutex::new(receiver),
            closed: self.closed.child_token(),
            deadline: Some(registration),
        })
    }
    pub(crate) fn close(&self) {
        self.closed.cancel()
    }
}
impl EventSink for Events {
    fn emit(&self, event: CoreEvent) -> Result<(), EventError> {
        self.publish(event.name(), event.payload())
            .map_err(|e| EventError::Delivery(e.to_string()))
    }
}
#[derive(uniffi::Object)]
pub struct Subscription {
    receiver: AsyncMutex<broadcast::Receiver<StreamUpdate>>,
    deadline: Option<app_core::plan::DeadlineSubscription>,
    closed: CancellationToken,
}
#[uniffi::export]
impl Subscription {
    pub fn unsubscribe(&self) -> Result<(), SdkError> {
        self.closed.cancel();
        if let Some(deadline) = &self.deadline {
            deadline.unsubscribe();
        }
        Ok(())
    }
    pub async fn next(&self) -> Result<StreamUpdate, SdkError> {
        tokio::select! {
            biased;
            _=self.closed.cancelled()=>Err(SdkError::Closed),
            result=async {self.receiver.lock().await.recv().await}=>match result{
                Ok(update)=>Ok(update),
                Err(broadcast::error::RecvError::Lagged(missed))=>Ok(StreamUpdate::SnapshotRequired{missed}),
                Err(broadcast::error::RecvError::Closed)=>Err(SdkError::Closed),
            }
        }
    }
}
