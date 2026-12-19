//! The stores of cookies and site data behind the views.
//!
//! Every ordinary view uses the **shared** store, which outlives them. A view
//! can have an **isolated** one instead (`Browser::ensure_isolated`): empty
//! when the view is made, seen by no other view, and gone when it is disposed.
//!
//! Core writes and clears the shared store (`SharedStore`) and never reads it.
//! It reads an isolated one (`Browser::isolated_cookies`) and never writes it.
//!
//! Every write and clear of the shared store goes through one queue
//! (`StoreQueue`), in order, and the queue never moves past a call the
//! platform has not answered: a write a caller stopped waiting for still lands
//! before anything queued behind it, never after the clear that follows. The
//! queue alone drops a stale write: the caller closes admission before it
//! queues a clear, and a write queued under the old admission, or no longer
//! the one to make, is answered without reaching the platform.
//! A call that runs past `WEB_STORE_LIMIT` makes the store unusable until it
//! answers: no write is admitted meanwhile.

use crate::{http::BoxFuture, lock::Guarded, tasks::RuntimeTasks};
use serde::{Deserialize, Serialize};
use std::{
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};
use tokio::sync::{mpsc, oneshot};

/// A call the platform has not answered after this makes the store unusable
/// until it does: no write is admitted meanwhile. Within it, shutdown waits
/// for the answer.
pub const WEB_STORE_LIMIT: Duration = Duration::from_secs(10);

/// The date of an `Expires` attribute.
pub const HTTP_DATE: &str = "%a, %d %b %Y %H:%M:%S GMT";

/// One cookie as a server sent it.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebCookie {
    /// The response URL it came with.
    pub url: String,
    /// The raw `Set-Cookie` value. A `Domain` keeps its leading dot: a
    /// platform must parse it as a browser receives it, never rebuild it
    /// from properties (that turns a domain cookie into a host-only one).
    pub set_cookie: String,
}

/// One cookie as a shell read it from its web store, with every attribute
/// the platform keeps.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WebCookieRead {
    pub name: String,
    pub value: String,
    /// A domain cookie's has a leading dot; without one it is host-only.
    pub domain: String,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
    /// The `SameSite` value (`None`, `Lax`, `Strict`); `None` when the
    /// platform reports none.
    pub same_site: Option<String>,
    /// The expiry in Unix seconds; `None` for a session cookie.
    pub expires: Option<i64>,
}

impl WebCookieRead {
    /// The cookie as the `Set-Cookie` line a browser would have received.
    pub fn cookie(&self) -> WebCookie {
        let mut parts = vec![format!("{}={}", self.name, self.value)];
        if self.domain.starts_with('.') {
            parts.push(format!("Domain={}", self.domain));
        }
        parts.push(format!("Path={}", self.path));
        if self.secure {
            parts.push("Secure".to_owned());
        }
        if self.http_only {
            parts.push("HttpOnly".to_owned());
        }
        if let Some(same_site) = &self.same_site {
            parts.push(format!("SameSite={same_site}"));
        }
        if let Some(at) = self
            .expires
            .and_then(|at| chrono::DateTime::from_timestamp(at, 0))
        {
            parts.push(format!("Expires={}", at.format(HTTP_DATE)));
        }
        WebCookie {
            url: format!(
                "https://{}{}",
                self.domain.trim_start_matches('.'),
                self.path
            ),
            set_cookie: parts.join("; "),
        }
    }
}

/// The shell's port into the shared store. A call resolves once the platform
/// confirmed it, however long that takes: the queue bounds the wait, never the
/// shell.
pub trait SharedStore: Send + Sync {
    /// Writes `cookies` in order through the platform's own `Set-Cookie`
    /// parser and resolves once the store has committed every one.
    fn write(&self, cookies: Vec<WebCookie>) -> BoxFuture<'_, Result<(), String>>;
    /// Removes the cookies of every website the views are for and the storage
    /// its pages keep, and resolves once the platform confirmed it. That much
    /// every platform removes; a platform whose store allows it removes the
    /// sites' caches too, which no sign-in depends on.
    fn clear(&self) -> BoxFuture<'_, Result<(), String>>;
}

/// Why a write or clear did not happen.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StoreError {
    /// The shell has no shared store.
    Unsupported,
    /// The admission it was queued under closed, or it is no longer the write
    /// to make.
    Stale,
    /// A call ran past `WEB_STORE_LIMIT` and has not answered, or the queue
    /// stopped.
    Unavailable,
    /// The platform's own error.
    Platform(String),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => formatter.write_str("the shell has no web cookie store"),
            Self::Stale => formatter.write_str("the write was stale before its turn"),
            Self::Unavailable => formatter.write_str("the web cookie store is unavailable"),
            Self::Platform(message) => formatter.write_str(message),
        }
    }
}

/// Whether a write is still the one to make, asked right before it reaches
/// the platform.
pub type Valid = Box<dyn Fn() -> bool + Send>;

enum Command {
    Write {
        admission: u64,
        cookies: Vec<WebCookie>,
        valid: Valid,
        done: oneshot::Sender<Result<(), StoreError>>,
    },
    Clear {
        done: oneshot::Sender<Result<(), StoreError>>,
    },
}

#[derive(Default)]
struct QueueState {
    /// Grows when admission closes. A write carries the value it was queued
    /// under.
    admission: u64,
    /// Grows once the platform confirmed a clear.
    storage: u64,
    /// A call ran past `WEB_STORE_LIMIT` and has not answered.
    stuck: bool,
}

#[derive(Default)]
struct Shared {
    seed: OnceLock<Arc<dyn SharedStore>>,
    state: Mutex<QueueState>,
}

/// The one way to the shared store.
#[derive(Default)]
pub struct StoreQueue {
    shared: Arc<Shared>,
    commands: OnceLock<mpsc::UnboundedSender<Command>>,
}

impl StoreQueue {
    pub fn attach(&self, seed: Arc<dyn SharedStore>) -> bool {
        self.shared.seed.set(seed).is_ok()
    }

    pub fn attached(&self) -> bool {
        self.shared.seed.get().is_some()
    }

    /// Grows with every clear the platform confirmed.
    pub fn storage(&self) -> u64 {
        self.shared.state.guard().storage
    }

    /// Whether a write would be admitted now.
    pub fn usable(&self) -> bool {
        self.attached() && !self.shared.state.guard().stuck
    }

    /// Closes admission: a write queued before this is dropped when its turn
    /// comes.
    pub fn close_admission(&self) {
        self.shared.state.guard().admission += 1;
    }

    /// The queue's runner starts with the first command, on the caller's
    /// runtime, and ends with Core's runtime tasks: a call the platform has
    /// already been handed is waited for until it answers or runs past its
    /// limit.
    fn sender(&self, tasks: &RuntimeTasks) -> Option<&mpsc::UnboundedSender<Command>> {
        if let Some(sender) = self.commands.get() {
            return Some(sender);
        }
        let (sender, mut receiver) = mpsc::unbounded_channel::<Command>();
        let shared = self.shared.clone();
        let stop = tasks.clone();
        let started = tasks.spawn(async move {
            loop {
                let command = tokio::select! {
                    biased;
                    _ = stop.closed() => break,
                    command = receiver.recv() => match command {
                        Some(command) => command,
                        None => break,
                    },
                };
                shared.run(command, &stop).await;
            }
            // Commands still queued are answered by their dropped senders.
        });
        if !started {
            return None;
        }
        let _ = self.commands.set(sender);
        self.commands.get()
    }

    /// Queues `cookies` and returns the wait for their completion. `valid` is asked once more right before the platform
    /// gets them.
    pub fn write(
        &self,
        tasks: &RuntimeTasks,
        cookies: Vec<WebCookie>,
        valid: Valid,
    ) -> oneshot::Receiver<Result<(), StoreError>> {
        let (done, wait) = oneshot::channel();
        if !self.attached() {
            let _ = done.send(Err(StoreError::Unsupported));
            return wait;
        }
        let admission = {
            let state = self.shared.state.guard();
            if state.stuck {
                let _ = done.send(Err(StoreError::Unavailable));
                return wait;
            }
            state.admission
        };
        let command = Command::Write {
            admission,
            cookies,
            valid,
            done,
        };
        match self.sender(tasks) {
            Some(sender) => {
                if let Err(mpsc::error::SendError(Command::Write { done, .. })) =
                    sender.send(command)
                {
                    let _ = done.send(Err(StoreError::Unavailable));
                }
            }
            None => {
                if let Command::Write { done, .. } = command {
                    let _ = done.send(Err(StoreError::Unavailable));
                }
            }
        }
        wait
    }

    /// Queues a clear and returns the wait for its completion. Close admission
    /// first.
    pub fn clear(&self, tasks: &RuntimeTasks) -> oneshot::Receiver<Result<(), StoreError>> {
        let (done, wait) = oneshot::channel();
        if !self.attached() {
            let _ = done.send(Err(StoreError::Unsupported));
            return wait;
        }
        match self.sender(tasks) {
            Some(sender) => {
                if let Err(mpsc::error::SendError(Command::Clear { done })) =
                    sender.send(Command::Clear { done })
                {
                    let _ = done.send(Err(StoreError::Unavailable));
                }
            }
            None => {
                let _ = done.send(Err(StoreError::Unavailable));
            }
        }
        wait
    }
}

impl Shared {
    async fn run(&self, command: Command, stop: &RuntimeTasks) {
        let Some(seed) = self.seed.get().cloned() else {
            match command {
                Command::Write { done, .. } | Command::Clear { done, .. } => {
                    let _ = done.send(Err(StoreError::Unsupported));
                }
            }
            return;
        };
        match command {
            Command::Write {
                admission,
                cookies,
                valid,
                done,
            } => {
                let admitted = {
                    let state = self.state.guard();
                    state.admission == admission && !state.stuck
                };
                if !admitted || !valid() {
                    let _ = done.send(Err(StoreError::Stale));
                    return;
                }
                let (count, started) = (cookies.len(), tokio::time::Instant::now());
                let result = self.answer(seed.write(cookies), stop).await;
                log::info!(target: "app_infra::web_view", "{count} web cookies written in {} ms", started.elapsed().as_millis());
                let _ = done.send(result);
            }
            Command::Clear { done } => {
                let result = self.answer(seed.clear(), stop).await;
                if result.is_ok() {
                    self.state.guard().storage += 1;
                }
                let _ = done.send(result);
            }
        }
    }

    /// The platform's answer to a call it was handed. Within
    /// `WEB_STORE_LIMIT` it is awaited as it is, shutdown included. Past it
    /// the store is unusable until the answer comes; the queue still waits
    /// for it, so nothing queued behind can overtake it, unless Core is
    /// shutting down.
    async fn answer<T>(
        &self,
        call: BoxFuture<'_, Result<T, String>>,
        stop: &RuntimeTasks,
    ) -> Result<T, StoreError> {
        tokio::pin!(call);
        let answered = tokio::select! {
            answer = &mut call => Some(answer),
            _ = tokio::time::sleep(WEB_STORE_LIMIT) => None,
        };
        let answer = match answered {
            Some(answer) => answer,
            None => {
                log::warn!(target: "app_infra::web_view", "the web cookie store did not answer in time; no writes until it does");
                self.state.guard().stuck = true;
                let answer = tokio::select! {
                    biased;
                    answer = &mut call => answer,
                    _ = stop.closed() => return Err(StoreError::Unavailable),
                };
                self.state.guard().stuck = false;
                log::info!(target: "app_infra::web_view", "the web cookie store answered late");
                answer
            }
        };
        answer.map_err(StoreError::Platform)
    }
}

#[cfg(any(test, feature = "test-support"))]
#[allow(clippy::unwrap_used)] // Also built for dependents’ tests.
#[path = "../tests/web_view__shared_store.rs"]
pub mod test_support;

#[cfg(test)]
#[path = "../tests/web_view__stores.rs"]
mod tests;
