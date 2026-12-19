//! Work that goes by a key: one run that every caller asking meanwhile joins
//! ([`Flights`]), and one turn at a time ([`Turns`]).

use super::{RuntimeTaskError, RuntimeTasks};
use std::{
    collections::HashMap,
    future::Future,
    hash::Hash,
    sync::{Arc, Mutex, Weak},
};
use tokio::sync::watch;

type Answer<T> = Option<Result<T, RuntimeTaskError>>;

struct Flight<T> {
    result: watch::Sender<Answer<T>>,
}

/// The runs under way, at most one per key.
pub struct Flights<K, T>(Arc<tokio::sync::Mutex<HashMap<K, Arc<Flight<T>>>>>);

impl<K, T> Default for Flights<K, T> {
    fn default() -> Self {
        Self(Arc::new(tokio::sync::Mutex::new(HashMap::new())))
    }
}

impl<K, T> Flights<K, T>
where
    K: Clone + Eq + Hash + Send + 'static,
    T: Clone + Send + Sync + 'static,
{
    /// What the run under way for `key` answers, or `work` when there is
    /// none. The run belongs to `tasks`, so it outlives a caller that goes
    /// away; a panic in it reaches every caller as `Panicked`.
    pub async fn join(
        &self,
        key: K,
        tasks: &RuntimeTasks,
        work: impl Future<Output = T> + Send + 'static,
    ) -> Result<T, RuntimeTaskError> {
        let (flight, leader) = {
            let mut flights = self.0.lock().await;
            if let Some(flight) = flights.get(&key) {
                (flight.clone(), false)
            } else {
                let (result, _) = watch::channel(None);
                let flight = Arc::new(Flight { result });
                flights.insert(key.clone(), flight.clone());
                (flight, true)
            }
        };
        let mut result = flight.result.subscribe();
        if leader {
            let flights = self.0.clone();
            let worker_flight = flight.clone();
            let worker_key = key.clone();
            if !tasks.spawn(async move {
                let outcome = tokio::spawn(work).await.map_err(RuntimeTaskError::from);
                flights.lock().await.remove(&worker_key);
                // Remove the completed flight before publishing its result so
                // a retry begun by a woken caller always starts fresh work.
                let _ = worker_flight.result.send_replace(Some(outcome));
            }) {
                self.0.lock().await.remove(&key);
                return Err(RuntimeTaskError::Stopped);
            }
        }
        loop {
            if let Some(value) = result.borrow().clone() {
                return value;
            }
            tokio::select! {
                _ = tasks.closed() => {
                    if let Some(value) = result.borrow().clone() { return value; }
                    return Err(RuntimeTaskError::Stopped);
                }
                changed = result.changed() => {
                    if changed.is_err() { return Err(RuntimeTaskError::Stopped); }
                }
            }
        }
    }

    /// How many callers wait for the run of `key`.
    #[cfg(any(test, feature = "test-support"))]
    pub async fn waiting(&self, key: &K) -> usize {
        let flights = self.0.lock().await;
        flights
            .get(key)
            .map_or(0, |flight| flight.result.receiver_count())
    }
}

/// One holder per key at a time. A key nobody holds or waits for is forgotten.
pub struct Turns<K>(Mutex<HashMap<K, Weak<tokio::sync::Mutex<()>>>>);

impl<K> Default for Turns<K> {
    fn default() -> Self {
        Self(Mutex::new(HashMap::new()))
    }
}

impl<K: Eq + Hash> Turns<K> {
    /// Waits for the turn of `key`, held until the guard is dropped; `tasks`
    /// closing ends the wait.
    pub async fn take(
        &self,
        key: K,
        tasks: &RuntimeTasks,
    ) -> Result<tokio::sync::OwnedMutexGuard<()>, RuntimeTaskError> {
        let lock = self.lock_of(key)?;
        tokio::select! {
            _ = tasks.closed() => Err(RuntimeTaskError::Stopped),
            guard = lock.lock_owned() => Ok(guard),
        }
    }

    fn lock_of(&self, key: K) -> Result<Arc<tokio::sync::Mutex<()>>, RuntimeTaskError> {
        let mut locks = self.0.lock().map_err(|_| RuntimeTaskError::Panicked)?;
        locks.retain(|_, lock| lock.strong_count() > 0);
        if let Some(lock) = locks.get(&key).and_then(Weak::upgrade) {
            Ok(lock)
        } else {
            let lock = Arc::new(tokio::sync::Mutex::new(()));
            locks.insert(key, Arc::downgrade(&lock));
            Ok(lock)
        }
    }
}
