//! Ends a tunnel nobody uses, by the limits the app handed over with its
//! start, whether or not the app is still running: the school asks for
//! disconnecting as soon as possible, its VPN ports being few. The system
//! has no event for a tunnel going quiet, so its traffic counter is read
//! every `SAMPLE` while it is up, and only then.

use super::{end_tunnel, log, platform, Config, State};
use std::time::{Duration, Instant};
use vpn_protocol::{End, IdleLimits};

/// How often a tunnel's counters are read.
const SAMPLE: Duration = Duration::from_secs(15);

/// Watches tunnel `generation` from its coming up until it goes.
pub(crate) fn watch(cfg: Config, state: State, generation: u64, limits: IdleLimits) {
    std::thread::spawn(move || {
        let mut idleness = Idleness::new(limits, Instant::now());
        loop {
            let inner = state.wait_while(state.lock(), SAMPLE, |inner| {
                inner.tunnel_of(generation).is_some()
            });
            // Gone, or its sample is due; either way the lock is not held
            // while the counters are read.
            let Some((index, address)) = inner
                .tunnel
                .as_ref()
                .filter(|tunnel| tunnel.generation == generation)
                .map(|tunnel| (platform::tunnel_index(tunnel), tunnel.address.clone()))
            else {
                return;
            };
            drop(inner);
            // A counter that cannot be read is no reason to end it.
            let Some(bytes) = index.and_then(platform::traffic) else {
                continue;
            };
            let open = address
                .and_then(|address| address.parse().ok())
                .is_some_and(platform::has_connections);
            let Some(end) = idleness.observe(Instant::now(), bytes, open) else {
                continue;
            };
            log(&cfg, &format!("tunnel {end:?}; disconnecting"));
            end_tunnel(&cfg, &state, generation, end);
            return;
        }
    });
}

/// When a tunnel was last used or held a connection, against the limits.
pub(crate) struct Idleness {
    limits: IdleLimits,
    /// The counter at the start of the current use window, and that start.
    window: Option<(u64, Instant)>,
    used: Instant,
    held: Instant,
}

impl Idleness {
    pub(crate) fn new(limits: IdleLimits, now: Instant) -> Self {
        Self {
            limits,
            window: None,
            used: now,
            held: now,
        }
    }

    /// The tunnel's byte counter and whether a TCP connection is open
    /// through it, read at `now`; `Some` when it is to be ended.
    pub(crate) fn observe(&mut self, now: Instant, bytes: u64, open: bool) -> Option<End> {
        let secs = Duration::from_secs;
        let (start_bytes, start) = *self.window.get_or_insert((bytes, now));
        if bytes.wrapping_sub(start_bytes) >= self.limits.use_bytes {
            self.used = now;
            self.window = Some((bytes, now));
        } else if now.duration_since(start) >= secs(self.limits.use_window_secs) {
            self.window = Some((bytes, now));
        }
        if open {
            self.held = now;
        }
        if now.duration_since(self.used) >= secs(self.limits.unused_secs) {
            Some(End::Unused)
        } else if now.duration_since(self.used.max(self.held)) >= secs(self.limits.quiet_secs) {
            Some(End::Idle)
        } else {
            None
        }
    }
}

#[cfg(test)]
#[path = "tests/idle.rs"]
mod tests;
