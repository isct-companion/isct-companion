//! The keyed reads, the school's and the public ones: planned by
//! `super::school::planner`, read by each source's executor, shown as
//! `super::status` and run by the [`PlanEngine`]. [`SyncJob`] owns what they
//! share while Core runs.
mod directive;
mod driver;
mod duties;
mod hints;
mod inputs;
mod lanes;
#[cfg(feature = "agent")]
mod one_off;
mod plan_engine;
mod planning;
mod presses;
mod record;
mod runs;

use app_infra::lock::Guarded;
#[cfg(feature = "agent")]
pub use one_off::ReadRequest;
pub use plan_engine::{AdmissionGuard, PlanEngine, PlanHints};
pub use presses::ReadRefused;

use super::{
    engine::{Lease, WakeDirective},
    public::{announcements, references},
    school::{self, holds::Credentials, KeyEnd, SchoolReaders},
    status::{
        snapshot::{self, Shown},
        SyncSnapshot,
    },
};
use crate::events::{IngestOutcome, JobEvent, JobEvents};
use app_local::store::DataStore;
use app_rules::freshness::{Dataset, Key};
use app_rules::school::site::SchoolSite;
use app_school::moodle::LmsReader;
use app_school::session::auth::{SchoolAuthProfile, SchoolAuthService};
use app_school::session::AccountWait;
use app_school::session::SchoolSessionSnapshot;
use planning::Planning;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
};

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
struct SyncJob {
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

impl SyncJob {
    fn new(store: DataStore, auth: Arc<SchoolAuthService>) -> Self {
        Self {
            store,
            auth,
            events: OnceLock::new(),
            school: Mutex::new(None),
            accounts: Mutex::default(),
            probes: Default::default(),
            shown: Mutex::default(),
            published: Mutex::default(),
        }
    }

    fn readers(&self) -> Option<SchoolReaders> {
        self.school.guard().clone()
    }

    /// The credential facts as the school sessions hold them now. Read before
    /// the engine's lock is taken: the sessions call back into the engine when
    /// they change, never the other way round under a lock.
    fn live(&self) -> Credentials {
        match self.readers() {
            Some(readers) => school::credentials(&readers),
            None => Credentials::default(),
        }
    }

    /// Reads and commits one leased key. `reader` is the LMS transport, shared
    /// by the keys of one worker.
    async fn read(&self, reader: &mut Option<LmsReader>, lease: &Lease) -> KeyEnd {
        // No sessions: the planner's admission holds these keys.
        let unattached = |profile| KeyEnd::Blocked {
            profile,
            wait: AccountWait::Person,
            version: Credentials::default().version,
            source: String::new(),
        };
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
    }

    /// After every engine turn: the progress may have changed, and so did the
    /// directive when given.
    fn publish(&self, engine: &PlanEngine, directive: Option<WakeDirective>) {
        let snapshot = engine.snapshot();
        let changed = {
            let mut published = self.published.guard();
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
    /// Where snapshots go. Set once, by the facade.
    pub fn set_events(&self, events: JobEvents) {
        let _ = self.0.job.events.set(events);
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
        *self.0.job.school.guard() = Some(readers);
        {
            let mut accounts = self.0.job.accounts.guard();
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
            let mut accounts = self.0.job.accounts.guard();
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
        let state = self.0.state.guard();
        snapshot::build(snapshot::Parts {
            generation: self.generation(),
            resetting: state.closed > 0,
            batches: &state.batches,
            leased: &state.leases.keys().cloned().collect(),
            plan: &state.plan,
            sessions: &self.0.job.accounts.guard().shown,
            inputs: &state.job.inputs,
            now: app_infra::clock::now(),
        })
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
            store: self.0.job.store.clone(),
            pass: super::engine::Pass {
                gate: self.0.gate.clone(),
                generation,
                resources: Vec::new(),
            },
        }
        .write(None, work)
        .is_ok()
    }
}

#[cfg(test)]
#[path = "../tests/jobs__sync.rs"]
mod tests;
