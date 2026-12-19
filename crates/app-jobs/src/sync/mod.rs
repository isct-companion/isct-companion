//! The keyed reads of the plan engine put together: the school's and the
//! public keys, planned by `super::school::planner`, read by each source's
//! executor and shown as `super::status`. It owns what they share while Core
//! runs, and is where callers find the [`PlanEngine`].
mod hints;
mod inputs;
#[cfg(any(test, feature = "agent"))]
mod one_off;
mod record;

use app_rules::freshness::{Dataset, Key};
#[cfg(any(test, feature = "agent"))]
pub use one_off::{ReadRefused, ReadRequest};

use super::{
    engine::{self, guard, Asked, Ended, Plan, Presence, ReadJob, WakeDirective, Written},
    public::{announcements, references},
    school::{
        self,
        holds::{self, Credentials, Facts, Held, Waited},
        inputs::Inputs,
        keys::{self, Lane},
        planner::{self, Candidate, Group},
        KeyEnd, Lease, SchoolReaders, View,
    },
    status::{
        snapshot::{self, Shown},
        SyncSnapshot,
    },
};
use crate::events::{IngestOutcome, JobEvent, JobEvents};
use app_infra::http::BoxFuture;
use app_local::store::DataStore;
use app_rules::school::site::SchoolSite;
use app_school::moodle::LmsReader;
use app_school::session::auth::{SchoolAuthProfile, SchoolAuthService};
use app_school::session::SchoolSessionSnapshot;
use app_school::session::{AccountWait, Network, KEY_DEADLINE};
use chrono::{DateTime, Utc};
use hints::Target;
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, OnceLock},
    time::Instant,
};

pub type PlanEngine = engine::PlanEngine<SyncJob>;
pub type PlanHints = engine::PlanHints<SyncJob>;

/// The accounts as their session snapshots last said, for the status line
/// only: the planner never reads them.
#[derive(Default)]
struct Accounts {
    shown: HashMap<SchoolAuthProfile, Shown>,
    /// The revision `shown` came from: session events may arrive out of
    /// order, and the highest revision is the current one.
    revision: u64,
}

/// What the keyed reads share while Core runs.
pub struct SyncJob {
    store: DataStore,
    auth: Arc<SchoolAuthService>,
    events: OnceLock<JobEvents>,
    school: Mutex<Option<SchoolReaders>>,
    accounts: Mutex<Accounts>,
    probes: references::IndexProbes,
    /// Keys a page showed since the last evaluation; touched for gc.
    shown: Mutex<Vec<Key>>,
    published: Mutex<Option<SyncSnapshot>>,
}

/// What the planner decides from, under the engine's lock.
#[derive(Default)]
pub(crate) struct Planning {
    facts: Facts,
    inputs: Inputs,
    opens: HashMap<View, Instant>,
    requests: Vec<(Target, Instant)>,
    /// An LMS refresh waits for its course list before naming its courses.
    follow_lms: Option<Instant>,
}

impl AsRef<Presence> for Planning {
    fn as_ref(&self) -> &Presence {
        &self.facts.presence
    }
}

impl AsMut<Presence> for Planning {
    fn as_mut(&mut self) -> &mut Presence {
        &mut self.facts.presence
    }
}

impl SyncJob {
    fn readers(&self) -> Option<SchoolReaders> {
        guard(&self.school).clone()
    }
}

impl ReadJob for SyncJob {
    type Lane = Lane;
    type Held = Held;
    type Group = Group;
    type State = Planning;
    type Inputs = Inputs;
    type Live = Credentials;
    type Store = DataStore;
    /// The LMS transport, shared by the keys of one worker.
    type Reader = Option<LmsReader>;
    type End = KeyEnd;

    const LANES: &'static [(Lane, usize)] = &Lane::SLOTS;
    const DEADLINE: std::time::Duration = KEY_DEADLINE;

    /// The credential facts as the school sessions hold them now.
    fn live(&self) -> Credentials {
        match self.readers() {
            Some(readers) => school::credentials(&readers),
            None => Credentials::default(),
        }
    }

    fn load(&self) -> BoxFuture<'_, Option<Inputs>> {
        Box::pin(self.load_inputs())
    }

    fn asked(state: &mut Planning, inputs: Inputs, at: Instant, now: DateTime<Utc>) -> Vec<Asked> {
        state.inputs = inputs;
        state
            .opens
            .retain(|_, opened| at.saturating_duration_since(*opened) < engine::INTENT_LIFETIME);
        let mut asked = Vec::new();
        for (target, at) in std::mem::take(&mut state.requests) {
            asked.extend(target.keys(&state.inputs, at, now));
            if target.reads_lms_list() {
                state.follow_lms = Some(at);
            }
        }
        asked
    }

    fn plan(
        state: &mut Planning,
        credentials: &Credentials,
        manual: &HashMap<Key, Option<String>>,
        leased: &HashSet<Key>,
        now: DateTime<Utc>,
    ) -> Plan<Self> {
        state.facts.paused.retain(|_, until| *until > now);
        // A wait seen under facts that moved since holds nothing. One a read
        // settled after these facts were read is newer, and stays.
        state
            .facts
            .waited
            .retain(|_, waited| waited.version >= credentials.version);
        let opens: Vec<View> = state.opens.keys().cloned().collect();
        let (inputs, facts) = (&state.inputs, &state.facts);
        let candidates = planner::plan(inputs, facts, credentials, &opens, manual, leased, now);
        let next_due =
            |foreground| planner::next_due(inputs, foreground, &candidates, &opens, manual, now);
        let foreground = facts.presence.foreground;
        let next = next_due(foreground);
        // The shell hands the OS the directive it holds when it leaves the
        // front, before Core hears of it.
        let background = if foreground { next_due(false) } else { next };
        Plan {
            candidates,
            next,
            background,
        }
    }

    fn hold(
        candidate: &Candidate,
        state: &Planning,
        credentials: &Credentials,
        now: DateTime<Utc>,
    ) -> Option<Held> {
        holds::hold(
            &candidate.key,
            candidate.priority,
            candidate.depth,
            &state.inputs,
            &state.facts,
            credentials,
            now,
        )
    }

    fn lane_hold(lane: Lane, state: &Planning, now: DateTime<Utc>) -> Option<Held> {
        holds::request_hold(lane, None, &state.facts, None, now)
    }

    fn read<'a>(
        &'a self,
        reader: &'a mut Option<LmsReader>,
        lease: &'a Lease,
    ) -> BoxFuture<'a, KeyEnd> {
        // No sessions: the planner's admission holds these keys.
        let unattached = |profile| KeyEnd::Blocked {
            profile,
            wait: AccountWait::Person,
            version: Credentials::default().version,
            source: String::new(),
        };
        Box::pin(async move {
            match lease.key.dataset {
                Dataset::LmsEnrolment
                | Dataset::LmsDeadlines
                | Dataset::LmsCourse
                | Dataset::LmsAssign
                | Dataset::LmsHistory => match self.readers() {
                    Some(readers) => school::read_lms_key(&readers, reader, lease).await,
                    None => unattached(SchoolAuthProfile::Science),
                },
                Dataset::KyomuPage => match self.readers() {
                    Some(readers) => {
                        let events = self.events.get();
                        let emit = |state, changed, message| {
                            if let Some(events) = events {
                                events(JobEvent::SchoolIngest(IngestOutcome {
                                    site: SchoolSite::Kyomu,
                                    kind: lease.key.key.clone(),
                                    state,
                                    changed,
                                    message,
                                }));
                            }
                        };
                        school::read_kyomu_page(&readers, &emit, lease).await
                    }
                    None => unattached(SchoolAuthProfile::TokyoTech),
                },
                Dataset::Reference => references::read_reference(lease, &self.probes).await,
                Dataset::Announcements => announcements::read(lease).await,
            }
        })
    }

    fn record<'a>(&'a self, lease: &'a Lease, end: &'a KeyEnd) -> BoxFuture<'a, Written> {
        Box::pin(record::record_end(lease, end))
    }

    fn settled(state: &mut Planning, ended: Ended<'_, Self>) -> bool {
        let Ended {
            lease,
            end,
            written,
            plan,
            live: credentials,
        } = ended;
        let key = &lease.key;
        match &written.after {
            Some(after) => {
                state.inputs.states.insert(key.clone(), after.clone());
            }
            None => {
                if !matches!(end, KeyEnd::Stale) {
                    state.inputs.states.remove(key);
                }
            }
        }
        if let Some((beside, after)) = &written.beside {
            state.inputs.states.insert(beside.clone(), after.clone());
        }
        let mut replan = false;
        match end {
            KeyEnd::Done { .. } => {
                state.facts.paused.remove(&Lane::of(key.dataset).host());
                // Keys held for this one (`keys::prerequisite`) are due now.
                replan = plan
                    .iter()
                    .any(|candidate| keys::prerequisite(&candidate.key).as_ref() == Some(key));
            }
            // Decided under the facts in force now: this key at this depth is
            // not leased again until they move. Other keys wait only by the
            // facts themselves.
            KeyEnd::Blocked {
                profile,
                wait,
                version,
                ..
            } if *version == credentials.version => {
                log::info!(target: "app_jobs::sync", "{key} ended waiting for {profile:?} ({wait:?}) at credential version {version}");
                state.facts.waited.insert(
                    (key.clone(), lease.depth),
                    Waited {
                        version: *version,
                        held: Held::Account {
                            profile: *profile,
                            wait: wait.clone(),
                        },
                    },
                );
                replan = true;
            }
            // The facts moved since the sessions decided (a Connect or Retry
            // landed meanwhile): the verdict is stale, only its run is kept.
            KeyEnd::Blocked {
                profile, version, ..
            } => {
                log::info!(target: "app_jobs::sync", "{key} ended waiting for {profile:?} at credential version {version}, now {}; not held", credentials.version);
                replan = true;
            }
            KeyEnd::Offline { .. } => replan = true,
            // The stored course list changed under the read: plan from it again.
            KeyEnd::NotEnrolled { .. } => replan = true,
            KeyEnd::HostPaused { host, until, .. } => {
                state.facts.paused.insert(*host, *until);
                replan = true;
            }
            KeyEnd::Failed { .. } | KeyEnd::Cancelled { .. } | KeyEnd::Stale => {}
        }
        if key.dataset == Dataset::LmsEnrolment
            && !matches!(end, KeyEnd::Cancelled { .. } | KeyEnd::Stale)
        {
            if let Some(at) = state.follow_lms.take() {
                state.requests.push((Target::LmsCurrentCourses, at));
            }
            // New courses bring new keys.
            replan = true;
        }
        replan
    }

    fn publish(&self, engine: &PlanEngine, directive: Option<WakeDirective>) {
        let snapshot = engine.snapshot();
        let changed = {
            let mut published = guard(&self.published);
            let changed = published.as_ref() != Some(&snapshot);
            if changed {
                *published = Some(snapshot.clone());
            }
            changed
        };
        let Some(events) = self.events.get() else {
            return;
        };
        if changed {
            events(JobEvent::SyncSnapshot(snapshot));
        }
        if let Some(directive) = directive {
            events(JobEvent::WakeDirective(directive));
        }
    }
}

/// The accounts as the status line shows them.
fn shown(snapshot: &SchoolSessionSnapshot) -> HashMap<SchoolAuthProfile, Shown> {
    [SchoolAuthProfile::Science, SchoolAuthProfile::TokyoTech]
        .into_iter()
        .map(|profile| {
            let session = snapshot.profile(profile);
            (
                profile,
                Shown {
                    state: session.state,
                    presentation: session.presentation.clone(),
                    maintenance: session
                        .maintenance
                        .as_ref()
                        .and_then(|maintenance| maintenance.notice.clone()),
                },
            )
        })
        .collect()
}

impl PlanEngine {
    pub fn new(store: DataStore, auth: Arc<SchoolAuthService>, network: Network) -> Self {
        let job = SyncJob {
            store: store.clone(),
            auth,
            events: OnceLock::new(),
            school: Mutex::new(None),
            accounts: Mutex::default(),
            probes: Default::default(),
            shown: Mutex::default(),
            published: Mutex::default(),
        };
        let planning = Planning {
            facts: Facts {
                network,
                ..Facts::default()
            },
            ..Planning::default()
        };
        Self::over(job, store, planning)
    }

    /// Where snapshots go. Set once, by the facade.
    pub fn set_events(&self, events: JobEvents) {
        let _ = self.job().events.set(events);
    }

    /// The school sessions and clients LMS and 教務Web keys read with. The
    /// planner is told whenever their credential facts move.
    pub fn attach_school(&self, readers: SchoolReaders) {
        let snapshot = readers.sessions.snapshot();
        let hints = self.hints();
        readers
            .sessions
            .credential_signal()
            .listen(Arc::new(move || {
                if let Some(engine) = hints.engine() {
                    engine.reevaluate();
                }
            }));
        *guard(&self.job().school) = Some(readers);
        {
            let mut accounts = guard(&self.job().accounts);
            if snapshot.revision >= accounts.revision {
                accounts.shown = shown(&snapshot);
                accounts.revision = snapshot.revision;
            }
        }
        self.reevaluate();
    }

    /// Folds the session snapshot into the status line; the planner never
    /// reads it. The facade's event relay calls this for each session change.
    pub(crate) fn observe(&self, snapshot: &SchoolSessionSnapshot) {
        let sessions = shown(snapshot);
        {
            let mut accounts = guard(&self.job().accounts);
            if snapshot.revision < accounts.revision {
                return;
            }
            accounts.revision = snapshot.revision;
            if accounts.shown == sessions {
                return;
            }
            accounts.shown = sessions;
        }
        self.wake();
    }

    /// The current snapshot, as last sent or newer.
    pub fn snapshot(&self) -> SyncSnapshot {
        self.progress(|progress| {
            snapshot::build(snapshot::Parts {
                generation: progress.generation,
                resetting: progress.resetting,
                batches: progress.batches,
                leased: progress.leased,
                plan: progress.plan,
                sessions: &guard(&self.job().accounts).shown,
                inputs: &progress.job.inputs,
                now: app_infra::clock::now(),
            })
        })
    }

    /// Stops leasing, cancels in-flight reads, bumps the generation: a task
    /// of an old generation never writes. Dropping the guard reopens.
    pub async fn close_admission(&self) -> engine::AdmissionGuard<SyncJob> {
        self.close(|state| {
            // A reset clears the sessions: a read finds out anew.
            state.facts.waited.clear();
            state.requests.clear();
            state.follow_lms = None;
        })
        .await
    }
}

#[cfg(feature = "test-support")]
impl PlanEngine {
    /// The commit gate an executor leased at `generation` writes through.
    pub fn write_for_test(
        &self,
        generation: u64,
        work: impl FnOnce(&app_local::store::Transaction<'_>) -> Result<(), app_local::store::DataError>,
    ) -> bool {
        school::LeaseWriter {
            store: self.job().store.clone(),
            pass: self.pass_for_test(generation),
        }
        .write(None, work)
        .is_ok()
    }
}

#[cfg(test)]
#[path = "../tests/jobs__sync.rs"]
mod tests;
