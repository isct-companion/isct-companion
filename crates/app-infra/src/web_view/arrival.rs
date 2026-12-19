//! Waiting for a page of a view to arrive or fail.

use super::{BrowserId, PageId};
use std::time::Duration;
use tokio::sync::watch;

/// Moves whenever a page of a view or popup arrived or failed.
pub struct PageMoves(watch::Sender<u64>);

impl Default for PageMoves {
    fn default() -> Self {
        Self(watch::channel(0).0)
    }
}

impl PageMoves {
    pub fn moved(&self) {
        self.0.send_modify(|moves| *moves += 1);
    }

    /// Hears every move from now on: taken before the navigation to wait for
    /// is sent.
    pub fn watch(&self) -> Arrival {
        Arrival(self.0.subscribe())
    }

    /// Opens pages one at a time, each once the one before `moved_on` or ran
    /// past `limit`. `open` is given the views already opened and opens the
    /// next one: it answers the page that view showed and whether the
    /// navigation was sent, or `None` when there is none left.
    pub async fn open_in_turn<S: Copy>(
        &self,
        limit: Duration,
        open: impl Fn(&[BrowserId<S>]) -> Option<(PageId<S>, bool)>,
        moved_on: impl Fn(PageId<S>) -> bool,
    ) {
        let mut opened = Vec::new();
        loop {
            let arrival = self.watch();
            let Some((page, sent)) = open(&opened) else {
                return;
            };
            opened.push(page.browser);
            if sent {
                arrival.until(limit, || moved_on(page)).await;
            }
        }
    }
}

pub struct Arrival(watch::Receiver<u64>);

impl Arrival {
    /// Waits, at most `limit`, until `done`: asked now and after every move.
    pub async fn until(mut self, limit: Duration, done: impl Fn() -> bool) {
        let _ = tokio::time::timeout(limit, async {
            while !done() {
                if self.0.changed().await.is_err() {
                    break;
                }
            }
        })
        .await;
    }
}

#[cfg(test)]
#[path = "../tests/web_view__arrival.rs"]
mod tests;
