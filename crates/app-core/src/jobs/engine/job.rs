//! What the engine asks of the keyed reads it runs: the one seam between
//! how reads are scheduled and what is read. A key is opaque here; which
//! keys exist, why one is due or waits, and how it is read are the job's.
use super::{Lease, PlanEngine, Priority, WakeDirective};
use app_infra::http::BoxFuture;
use app_rules::freshness::failure::ReadFailure;
use app_rules::freshness::{Key, KeyState};
use chrono::{DateTime, Utc};
use std::{
    collections::{HashMap, HashSet},
    fmt,
    hash::Hash,
    time::{Duration, Instant},
};

/// Which form of a key a read takes, where its reader has two.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(crate) enum Depth {
    /// An automatic read: only what changes in use, over the light path.
    Light,
    /// The refresh button or the key's first read: everything the key holds.
    Full,
}

/// Why a key is wanted, leased in this order before priority
/// (`d/cy7j2w`): a refresh press, then what a visible page shows, then
/// what Core keeps current on its own.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(crate) enum Tier {
    Manual,
    Shown,
    Automatic,
}

/// One due key, ready to lease unless `held`.
#[derive(Clone, Debug)]
pub(crate) struct Candidate<L, G, H> {
    pub(crate) key: Key,
    pub(crate) lane: L,
    pub(crate) tier: Tier,
    /// Its place in the list of the page that shows it; within a tier and
    /// priority the page's order wins over the key's name.
    pub(crate) order: usize,
    pub(crate) priority: Priority,
    /// 0 missing, 1 stale; lower is leased first within a priority.
    pub(crate) rank: u8,
    pub(crate) held: Option<H>,
    /// The run it is counted in.
    pub(crate) group: G,
    /// What the key reads, in the person's words, for progress.
    pub(crate) title: Option<String>,
    /// Where the key is read from, when the key alone does not say.
    pub(crate) locator: Option<String>,
    pub(crate) depth: Depth,
    /// The key its read also writes, in the same operation.
    pub(crate) beside: Option<Key>,
    /// Read only while the app is in front.
    pub(crate) front_only: bool,
    /// Whether its run is part of the progress the shells show.
    pub(crate) shown: bool,
}

pub(crate) type Planned<J> =
    Candidate<<J as ReadJob>::Lane, <J as ReadJob>::Group, <J as ReadJob>::Held>;

/// Where the app stands, as the shell and a reset last said.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Presence {
    pub(crate) foreground: bool,
    pub(crate) suspended: bool,
    pub(crate) resetting: bool,
}

impl Default for Presence {
    fn default() -> Self {
        Self {
            foreground: true,
            suspended: false,
            resetting: false,
        }
    }
}

/// A key someone asked for by hand since the last evaluation.
pub(crate) struct Asked {
    pub(crate) key: Key,
    /// Narrows the run the key is shown in.
    pub(crate) scope: Option<String>,
    pub(crate) at: Instant,
    /// `None` is a refresh press, which joins a read in flight or a press of
    /// the last 30 s. `Some` wants a read leased at that resource revision or
    /// later (`PlanEngine::bump_resources`).
    pub(crate) after: Option<u64>,
}

/// What one evaluation decided.
pub(crate) struct Plan<J: ReadJob> {
    /// Every due key that is not leased, in lease order.
    pub(crate) candidates: Vec<Planned<J>>,
    /// When the plan next changes by time alone.
    pub(crate) next: Option<DateTime<Utc>>,
    /// The same with the app out of front: when an OS background
    /// opportunity would next find a key due.
    pub(crate) background: Option<DateTime<Utc>>,
}

/// Why the engine ended a read itself.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Cut {
    Cancelled,
    /// It ran past its deadline.
    Expired,
}

/// How a read ended, as far as the engine acts on it.
pub(crate) enum Verdict<'a> {
    /// It committed, changing this many rows.
    Done { changed: usize },
    /// Nothing landed, for a reason of the key's own; it backs off.
    Failed {
        kind: &'a ReadFailure,
        reason: &'a str,
    },
    /// The lease's generation or resource is gone; nothing was written.
    Stale,
    /// Nothing landed and the key is still wanted: it waits for a fact, or
    /// was cancelled.
    Waits,
}

/// The job's own account of how a read ended.
pub(crate) trait ReadEnd: Send + Sync {
    fn cut(by: Cut) -> Self;
    fn verdict(&self) -> Verdict<'_>;
}

/// The stored state a read left behind.
#[derive(Default)]
pub(crate) struct Written {
    /// The read key's, `None` when nothing is stored of it.
    pub(crate) after: Option<KeyState>,
    /// That of the key read beside it, when it committed with the read.
    pub(crate) beside: Option<(Key, KeyState)>,
}

/// One finished read, for the job to fold into what it plans from.
pub(crate) struct Ended<'a, J: ReadJob> {
    pub(crate) lease: &'a Lease<J::Store>,
    pub(crate) end: &'a J::End,
    pub(crate) written: &'a Written,
    pub(crate) plan: &'a [Planned<J>],
    /// The facts now; the read may have ended under older ones.
    pub(crate) live: &'a J::Live,
}

/// The keyed reads the engine plans, leases and runs.
pub(crate) trait ReadJob: Send + Sync + Sized + 'static {
    /// Where a key is read. Each lane has slots of its own.
    type Lane: Copy + fmt::Debug + Eq + Hash + Send + Sync + 'static;
    /// Why a read waits.
    type Held: Clone + fmt::Debug + PartialEq + Send + Sync + 'static;
    /// The run a key is counted in.
    type Group: Clone + Eq + Send + Sync + 'static;
    /// What the job plans from, kept under the engine's lock, the app's
    /// presence included.
    type State: AsRef<Presence> + AsMut<Presence> + Send + 'static;
    /// The stored facts one evaluation loads.
    type Inputs: Send + 'static;
    /// Facts their owners hold, as they are at one moment. Read before the
    /// engine's lock is taken: the owners call back into the engine when
    /// they change, never the other way round under a lock.
    type Live: Send + Sync + 'static;
    /// Where the readers write, behind the lease's gate.
    type Store: Clone + Send + Sync + 'static;
    /// What a worker keeps open from one key of its lane to the next.
    type Reader: Default + Send + 'static;
    type End: ReadEnd + 'static;

    /// Every lane, in the order their free slots are given out, with how
    /// many keys each reads at once.
    const LANES: &'static [(Self::Lane, usize)];
    /// The longest one key may take, from its start.
    const DEADLINE: Duration;

    fn live(&self) -> Self::Live;
    /// Loads the stored facts; `None` when they could not be read (its own
    /// to report), and the plan stays as it is.
    fn load(&self) -> BoxFuture<'_, Option<Self::Inputs>>;
    /// Takes `inputs` in and names the keys asked for by hand since the last
    /// evaluation.
    fn asked(
        state: &mut Self::State,
        inputs: Self::Inputs,
        at: Instant,
        now: DateTime<Utc>,
    ) -> Vec<Asked>;
    /// What is due besides the `leased` keys. `manual` holds the keys wanted
    /// by hand, each with its scope.
    fn plan(
        state: &mut Self::State,
        live: &Self::Live,
        manual: &HashMap<Key, Option<String>>,
        leased: &HashSet<Key>,
        now: DateTime<Utc>,
    ) -> Plan<Self>;
    /// Why a planned key may not be leased after all, asked again at that
    /// moment.
    fn hold(
        candidate: &Planned<Self>,
        state: &Self::State,
        live: &Self::Live,
        now: DateTime<Utc>,
    ) -> Option<Self::Held>;
    /// Why a one-off read queued for `lane` may not run after all.
    fn lane_hold(lane: Self::Lane, state: &Self::State, now: DateTime<Utc>) -> Option<Self::Held>;
    /// Reads and commits one leased key.
    fn read<'a>(
        &'a self,
        reader: &'a mut Self::Reader,
        lease: &'a Lease<Self::Store>,
    ) -> BoxFuture<'a, Self::End>;
    /// Stores how the read ended, the key's backoff included.
    fn record<'a>(
        &'a self,
        lease: &'a Lease<Self::Store>,
        end: &'a Self::End,
    ) -> BoxFuture<'a, Written>;
    /// Folds a finished read in; whether the plan must be made again now.
    fn settled(state: &mut Self::State, ended: Ended<'_, Self>) -> bool;
    /// After every engine turn: the progress may have changed
    /// (`PlanEngine::progress`), and so did the directive when given.
    fn publish(&self, engine: &PlanEngine<Self>, directive: Option<WakeDirective>);
}
