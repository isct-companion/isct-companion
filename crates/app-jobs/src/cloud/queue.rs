//! Works through the journal's queue, and decides which of its deliveries are
//! due and when the next one is.
use super::{
    document::unreadable,
    journal::{Job, Journal},
    local_version, CloudProvider, CloudServices, CloudSync, CloudSyncError, Delivery,
    DeliveryStatus, Direction, ProviderState,
};
use app_rules::merge::document::version;
use automerge::AutoCommit;
use chrono::{DateTime, Utc};
use std::{collections::HashSet, sync::atomic::Ordering};

/// What a task's deliveries brought.
#[derive(Default)]
struct Reached {
    /// A cloud was reached and keeps a copy.
    any: bool,
    /// What the clouds an upload reached keep together.
    uploaded: Option<AutoCommit>,
}

impl CloudSync {
    /// Works through the queue in order: each task goes to the clouds it is
    /// due at, one after another.
    pub(super) async fn run_queue(&self, services: &CloudServices) -> Result<(), CloudSyncError> {
        self.0.journal.edit(Journal::coalesce_uploads)?;
        let jobs = self.0.journal.read(|journal| journal.jobs.clone())?;
        let mut cooling = cooling_providers(&jobs, app_infra::clock::now().timestamp());

        for job in jobs {
            if self.0.tasks.is_closed() || self.0.interrupted.load(Ordering::Acquire) {
                return Err(CloudSyncError::Stopped);
            }
            let due = self.due_providers(&job, &cooling)?;
            if due.is_empty() {
                continue;
            }

            self.0
                .journal
                .edit(|journal| journal.state.syncing = true)?;
            self.publish(services)?;
            let reached = self.deliver_to(services, &job, due, &mut cooling).await?;

            // A cloud reached before another's edits came in still lacks them.
            if let Some(mut all) = reached.uploaded {
                let all = version(&mut all);
                self.0
                    .journal
                    .edit(|journal| journal.enqueue(&all, Direction::Upload))?;
            }
            // An explicit Pull never queues an upload.
            let relays = job.task.direction == Direction::Upload || !job.manual;
            if reached.any && relays && self.state()?.automatic {
                self.queue_latest(services).await?;
            }
        }

        self.0.journal.edit(Journal::prune)
    }

    /// Exchanges `job` with the clouds `due`. One that fails joins `cooling`.
    async fn deliver_to(
        &self,
        services: &CloudServices,
        job: &Job,
        due: Vec<CloudProvider>,
        cooling: &mut HashSet<CloudProvider>,
    ) -> Result<Reached, CloudSyncError> {
        let mut reached = Reached::default();
        for provider in due {
            if self.0.tasks.is_closed() {
                return Err(CloudSyncError::Stopped);
            }
            // Failed or turned off since the task was read.
            if cooling.contains(&provider) || !self.state()?.is_enabled(provider) {
                continue;
            }

            self.0.journal.change(|journal| {
                journal.state.syncing = true;
                let delivery = journal.delivery_mut(&job.task.id, provider)?;
                delivery.status = DeliveryStatus::Running;
                delivery.attempts = delivery.attempts.saturating_add(1);
                delivery.failure = None;
                Ok(())
            })?;
            self.publish(services)?;
            let mut outcome = self.deliver(services, job, provider).await;
            let stopped = matches!(&outcome, Err(CloudSyncError::Stopped));
            if outcome.is_err() {
                cooling.insert(provider);
            }
            self.record_delivery(&job.task, provider, &mut outcome)?;

            if let Ok(Some(mut copy)) = outcome {
                reached.any = true;
                if job.task.direction == Direction::Upload {
                    if let Some(others) = &mut reached.uploaded {
                        copy.merge(others).map_err(unreadable)?;
                    }
                    reached.uploaded = Some(copy);
                }
            }
            self.publish(services)?;
            if stopped {
                return Err(CloudSyncError::Stopped);
            }
        }
        Ok(reached)
    }

    /// Queues what this device holds after a delivery: edits made while it was
    /// in flight, and what a pull brought, for the other clouds.
    async fn queue_latest(&self, services: &CloudServices) -> Result<(), CloudSyncError> {
        let latest = local_version(&services.backup).await?;
        self.0.journal.edit(|journal| {
            let capture = self.capture_at();
            if capture.is_some_and(|at| at > app_infra::clock::now()) {
                // Applying the reply observed the in-flight edits too.
                // Let the scheduled capture reconsider them after quiet.
                journal.observed.clear();
            } else {
                journal.enqueue(&latest, Direction::Upload);
            }
        })
    }

    /// The clouds `job` goes to now.
    fn due_providers(
        &self,
        job: &Job,
        cooling: &HashSet<CloudProvider>,
    ) -> Result<Vec<CloudProvider>, CloudSyncError> {
        let now = app_infra::clock::now().timestamp();
        self.0.journal.read(|journal| {
            let is_due = |delivery: &&Delivery| {
                delivery.status != DeliveryStatus::Completed
                    && delivery.retry_at <= now
                    && !cooling.contains(&delivery.provider)
                    && journal.state.providers.iter().any(|row| {
                        row.provider == delivery.provider
                            && row.enabled
                            && wants_delivery(job, delivery, row)
                    })
            };
            let due = job.task.deliveries.iter().filter(is_due);
            due.map(|delivery| delivery.provider).collect()
        })
    }
}

/// The providers whose failed request still waits for its retry.
fn cooling_providers(jobs: &[Job], now: i64) -> HashSet<CloudProvider> {
    jobs.iter()
        .flat_map(|job| &job.task.deliveries)
        .filter(|delivery| delivery.awaits_retry() && delivery.retry_at > now)
        .map(|delivery| delivery.provider)
        .collect()
}

// Scheduling and delivery must agree on which pending jobs can run.
fn wants_delivery(job: &Job, delivery: &Delivery, provider: &ProviderState) -> bool {
    job.manual
        || (provider.blocked.is_none()
            && (job.task.direction == Direction::Pull
                || delivery.attempts > 0
                || provider.synced_version.as_ref() != Some(&job.task.version)))
}

/// When the queue's next delivery is due.
pub(super) fn queue_due(journal: &Journal, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let enabled = journal.state.providers.iter().filter(|row| row.enabled);
    enabled
        .filter_map(|row| provider_due(journal, row, now))
        .min()
}

/// A failed request delays all automatic deliveries to that provider, including
/// a pull queued while an upload waits to retry. Other providers run normally.
fn provider_due(
    journal: &Journal,
    provider: &ProviderState,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    let mut next: Option<DateTime<Utc>> = None;
    let mut retry = now;
    for job in &journal.jobs {
        for delivery in &job.task.deliveries {
            if delivery.provider != provider.provider
                || delivery.status == DeliveryStatus::Completed
            {
                continue;
            }
            let at = DateTime::from_timestamp(delivery.retry_at, 0).unwrap_or(now);
            if delivery.awaits_retry() {
                retry = retry.max(at);
            }
            if wants_delivery(job, delivery, provider) {
                next = Some(next.map_or(at, |earliest| at.min(earliest)));
            }
        }
    }
    next.map(|at| at.max(retry))
}
