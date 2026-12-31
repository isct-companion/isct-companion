//! The sync journal: the queue, the providers and what was last seen and sent,
//! kept as one record in a file of its own (`app_local::store::record_file`).
use super::{
    history::{history, recovery_point},
    CloudProvider, CloudSyncError, CloudVersion, Delivery, DeliveryStatus, Direction,
    ProviderState, SyncState, Task,
};
use app_local::store::record_file;
use app_rules::{merge::document::ahead, workspace::backup::BACKUP_SCHEMA_VERSION};
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, sync::Mutex};

/// A task sends or fetches the person's document as it is when it runs, so
/// the queue holds none.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Job {
    pub(super) task: Task,
    #[serde(default)]
    pub(super) manual: bool,
}

impl Job {
    fn is_for(&self, version: &str, direction: Direction) -> bool {
        self.task.direction == direction && self.task.version == version
    }

    fn is_waiting_upload(&self) -> bool {
        self.task.direction == Direction::Upload
            && !self.task.has(DeliveryStatus::Running)
            && self.task.has(DeliveryStatus::Pending)
    }

    /// Takes over the waiting deliveries of a later upload, with the larger
    /// part of each provider's retry budget used up.
    fn absorb(&mut self, later: &Job) {
        self.manual |= later.manual;
        later.task.version.clone_into(&mut self.task.version);
        for delivery in &later.task.deliveries {
            if delivery.status != DeliveryStatus::Pending {
                continue;
            }
            let own = &mut self.task.deliveries;
            match own.iter_mut().find(|d| d.provider == delivery.provider) {
                None => own.push(delivery.clone()),
                Some(saved) => {
                    saved.attempts = saved.attempts.max(delivery.attempts);
                    if delivery.retry_at > saved.retry_at {
                        saved.retry_at = delivery.retry_at;
                        saved.failure = delivery.failure.clone();
                    }
                }
            }
        }
    }
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Journal {
    #[serde(flatten)]
    pub(super) state: SyncState,
    #[serde(default)]
    pub(super) jobs: Vec<Job>,
    #[serde(default)]
    pub(super) observed: String,
    #[serde(default)]
    pub(super) latest_ms: i64,
    /// Rows and history of providers this binary cannot run. An unsigned macOS
    /// debug build has no iCloud but shares the journal with the signed app.
    #[serde(default)]
    pub(super) parked_providers: Vec<ProviderState>,
    #[serde(default)]
    pub(super) parked_versions: Vec<CloudVersion>,
}

impl Journal {
    /// Notes that this device's document is at `version`.
    pub(super) fn observe(&mut self, version: &str, schedule: bool) -> bool {
        if self.observed == version {
            return false;
        }
        version.clone_into(&mut self.observed);
        version.clone_into(&mut self.state.local_version);
        if schedule && self.state.automatic {
            self.enqueue(version, Direction::Upload);
        }
        true
    }

    pub(super) fn enqueue(&mut self, version: &str, direction: Direction) {
        let deliveries = self
            .state
            .providers
            .iter()
            .filter(|provider| provider.enabled)
            .filter(|provider| {
                direction == Direction::Pull || provider.synced_version.as_deref() != Some(version)
            })
            .filter(|provider| {
                !self.jobs.iter().any(|job| {
                    job.is_for(version, direction)
                        && job.task.deliveries.iter().any(|delivery| {
                            delivery.provider == provider.provider
                                && delivery.status != DeliveryStatus::Completed
                        })
                })
            })
            .map(|provider| Delivery::new(provider.provider))
            .collect::<Vec<_>>();
        if !deliveries.is_empty() {
            self.jobs.push(Job {
                manual: false,
                task: Task {
                    id: uuid::Uuid::now_v7().to_string(),
                    direction,
                    version: version.to_owned(),
                    created_at: app_infra::clock::now().to_rfc3339(),
                    deliveries,
                },
            });
        }
    }

    pub(super) fn request(&mut self, version: &str, direction: Direction) {
        self.enqueue(version, direction);
        for job in &mut self.jobs {
            if job.is_for(version, direction) {
                job.manual = true;
            }
        }
    }

    /// Several waiting uploads are one: whenever it runs, it sends what the
    /// document holds then. It keeps each provider's retry budget. Only the
    /// serial worker calls this, before taking its execution snapshot.
    pub(super) fn coalesce_uploads(&mut self) {
        let waiting = self
            .jobs
            .iter()
            .filter(|job| job.is_waiting_upload())
            .cloned()
            .collect::<Vec<_>>();
        let [first, _, ..] = waiting.as_slice() else {
            return;
        };

        let mut combined = first.clone();
        combined.task.deliveries.clear();
        for job in &waiting {
            combined.absorb(job);
        }
        // Keep completed receipts tied to their original snapshot and identifier.
        if first.task.has(DeliveryStatus::Completed) {
            combined.task.id = uuid::Uuid::now_v7().to_string();
        }

        for job in &mut self.jobs {
            if job.is_waiting_upload() {
                job.task
                    .deliveries
                    .retain(|d| d.status != DeliveryStatus::Pending);
            }
        }
        self.jobs.retain(|job| !job.task.deliveries.is_empty());
        self.jobs.push(combined);
    }

    /// Keeps the receipts of the last 10 finished tasks, and the versions
    /// newest first.
    pub(super) fn prune(&mut self) {
        let mut finished = 0;
        self.jobs.reverse();
        self.jobs.retain(|job| {
            if job.task.is_unfinished() {
                return true;
            }
            finished += 1;
            finished <= 10
        });
        self.jobs.reverse();
        self.state
            .versions
            .sort_by(|left, right| right.saved_at.cmp(&left.saved_at));
    }

    /// Forgets what was exchanged with `provider`, and what waited for it.
    pub(super) fn forget(&mut self, provider: CloudProvider) {
        self.state
            .versions
            .retain(|version| version.provider != provider);
        for job in &mut self.jobs {
            job.task
                .deliveries
                .retain(|delivery| delivery.provider != provider);
        }
    }

    pub(super) fn delivery_mut(
        &mut self,
        task: &str,
        provider: CloudProvider,
    ) -> Result<&mut Delivery, CloudSyncError> {
        self.jobs
            .iter_mut()
            .find(|job| job.task.id == task)
            .and_then(|job| {
                job.task
                    .deliveries
                    .iter_mut()
                    .find(|delivery| delivery.provider == provider)
            })
            .ok_or_else(|| CloudSyncError::Storage("Sync task missing".into()))
    }

    pub(super) fn recover(&mut self) {
        self.state.syncing = false;
        for job in &mut self.jobs {
            for delivery in &mut job.task.deliveries {
                if delivery.status == DeliveryStatus::Running {
                    delivery.status = DeliveryStatus::Pending;
                    delivery.retry_at = 0;
                }
            }
        }
    }

    /// Brings a journal another build may have saved to what this one runs:
    /// the providers `supported`, those newly here on when `authorized`.
    fn adopt(&mut self, supported: &[CloudProvider], authorized: &[CloudProvider]) {
        self.recover();
        self.park(supported);
        for provider in &mut self.state.providers {
            if provider
                .blocked
                .is_some_and(|mismatch| mismatch.found <= BACKUP_SCHEMA_VERSION)
            {
                provider.blocked = None;
                provider.failure = None;
            }
        }
        // Versions listed before the clouds kept the document itself named
        // whole copies, which are listed no more.
        for listed in [&mut self.state.versions, &mut self.parked_versions] {
            listed.retain(|version| recovery_point(&version.id).is_some());
        }
        // A provider absent from this binary cannot execute. Drop only its
        // transport deliveries, preserving other receipts.
        for job in &mut self.jobs {
            job.task
                .deliveries
                .retain(|delivery| supported.contains(&delivery.provider));
        }
        self.jobs.retain(|job| !job.task.deliveries.is_empty());

        let rows = &mut self.state.providers;
        for provider in supported {
            if !rows.iter().any(|row| row.provider == *provider) {
                let enabled = authorized.contains(provider) || *provider == CloudProvider::Icloud;
                rows.push(ProviderState::new(*provider, enabled));
            }
        }
        rows.sort_by_key(|row| row.provider != CloudProvider::GoogleDrive);
    }

    /// Moves rows and history between the live state and the parked lists, so
    /// a build without a provider neither shows it nor forgets it: the build
    /// that has it again finds its switch, acknowledgement and history unchanged.
    fn park(&mut self, supported: &[CloudProvider]) {
        for row in std::mem::take(&mut self.parked_providers) {
            if !supported.contains(&row.provider) {
                self.parked_providers.push(row);
            } else if !self
                .state
                .providers
                .iter()
                .any(|r| r.provider == row.provider)
            {
                self.state.providers.push(row);
            }
        }
        for version in std::mem::take(&mut self.parked_versions) {
            if !supported.contains(&version.provider) {
                self.parked_versions.push(version);
            } else if !self.state.versions.contains(&version) {
                self.state.versions.push(version);
            }
        }
        let (rows, parked): (Vec<_>, Vec<_>) = std::mem::take(&mut self.state.providers)
            .into_iter()
            .partition(|row| supported.contains(&row.provider));
        self.state.providers = rows;
        self.parked_providers
            .retain(|row| !parked.iter().any(|p| p.provider == row.provider));
        self.parked_providers.extend(parked);
        let (versions, parked): (Vec<_>, Vec<_>) = std::mem::take(&mut self.state.versions)
            .into_iter()
            .partition(|version| supported.contains(&version.provider));
        self.state.versions = versions;
        self.parked_versions.extend(parked);
    }

    pub(super) fn public_state(&self) -> SyncState {
        let mut state = self.state.clone();
        state.clock_skew = ahead(self.latest_ms, app_infra::clock::now());
        state.tasks = self.jobs.iter().map(|job| job.task.clone()).collect();
        state.history = history(&state.versions);
        let pending = state.tasks.iter().any(Task::is_unfinished);
        let mut on = state.providers.iter().filter(|row| row.enabled).peekable();
        state.uploaded = on.peek().is_some()
            && !pending
            && !state.local_version.is_empty()
            && on.all(|row| row.synced_version.as_ref() == Some(&state.local_version));
        state
    }
}

pub(super) struct JournalStore {
    pub(super) path: PathBuf,
    value: Mutex<Journal>,
}

impl JournalStore {
    pub(super) fn open(
        path: PathBuf,
        supported: &[CloudProvider],
        authorized: &[CloudProvider],
    ) -> Result<Self, CloudSyncError> {
        let mut journal = match record_file::open(&path).map_err(storage)? {
            Some(saved) => serde_json::from_str(&saved).map_err(|error| {
                CloudSyncError::Compatibility(format!("Invalid sync journal: {error}"))
            })?,
            None => Journal::default(),
        };
        journal.adopt(supported, authorized);
        persist(&path, &journal)?;
        Ok(Self { path, value: Mutex::new(journal) })
    }

    pub(super) fn change<T>(
        &self,
        update: impl FnOnce(&mut Journal) -> Result<T, CloudSyncError>,
    ) -> Result<T, CloudSyncError> {
        let mut guard = self
            .value
            .lock()
            .map_err(|_| CloudSyncError::Storage("Sync journal unavailable".into()))?;
        let mut next = guard.clone();
        let result = update(&mut next)?;
        // Idle passes must not fsync the whole journal: skip unchanged writes.
        if next != *guard {
            persist(&self.path, &next)?;
            *guard = next;
        }
        Ok(result)
    }

    /// [`Self::change`] for an update that cannot fail.
    pub(super) fn edit(&self, update: impl FnOnce(&mut Journal)) -> Result<(), CloudSyncError> {
        self.change(|journal| {
            update(journal);
            Ok(())
        })
    }

    pub(super) fn read<T>(&self, read: impl FnOnce(&Journal) -> T) -> Result<T, CloudSyncError> {
        self.value
            .lock()
            .map(|journal| read(&journal))
            .map_err(|_| CloudSyncError::Storage("Sync state unavailable".into()))
    }
}

fn persist(path: &std::path::Path, journal: &Journal) -> Result<(), CloudSyncError> {
    let serialized = serde_json::to_string(journal).map_err(storage)?;
    record_file::replace(path, &serialized).map_err(storage)
}

fn storage(error: impl ToString) -> CloudSyncError {
    CloudSyncError::Storage(error.to_string())
}
