//! Works through the journal's queue, and decides which of its deliveries are
//! due and when the next one is.
use super::{
    document::unreadable,
    journal::{delivery_mut, Job, Journal},
    local_version, CloudProvider, CloudServices, CloudSync, CloudSyncError, Delivery,
    DeliveryStatus, Direction, ProviderState,
};
use app_rules::merge::document::version;
use automerge::AutoCommit;

impl CloudSync {
    pub(super) async fn run_queue(&self, services: &CloudServices) -> Result<(), CloudSyncError> {
        self.0.journal.change(Journal::coalesce_uploads)?;
        let jobs = self.0.journal.read(|journal| journal.jobs.clone())?;
        let now = app_infra::clock::now().timestamp();
        let mut cooling = jobs
            .iter()
            .flat_map(|job| &job.task.deliveries)
            .filter(|delivery| {
                delivery.status == DeliveryStatus::Pending
                    && delivery.failure.is_some()
                    && delivery.retry_at > now
            })
            .map(|delivery| delivery.provider)
            .collect::<std::collections::HashSet<_>>();
        for job in jobs {
            if self.0.tasks.is_closed()
                || self
                    .0
                    .interrupted
                    .load(std::sync::atomic::Ordering::Acquire)
            {
                return Err(CloudSyncError::Stopped);
            }
            let now = app_infra::clock::now().timestamp();
            let mut due = Vec::new();
            for delivery in &job.task.deliveries {
                if self.delivery_due(&job, delivery, &cooling, now)? {
                    due.push(delivery.provider);
                }
            }
            if due.is_empty() {
                continue;
            }
            self.0.journal.change(|journal| {
                journal.state.syncing = true;
                Ok(())
            })?;
            self.publish(services)?;
            // What the clouds this job reached keep together.
            let mut convergence: Option<AutoCommit> = None;
            let mut delivered = false;
            for delivery in job.task.deliveries.clone() {
                if self.0.tasks.is_closed() {
                    return Err(CloudSyncError::Stopped);
                }
                if !due.contains(&delivery.provider)
                    || cooling.contains(&delivery.provider)
                    || !self
                        .state()?
                        .providers
                        .iter()
                        .any(|provider| provider.provider == delivery.provider && provider.enabled)
                {
                    continue;
                }
                self.0.journal.change(|journal| {
                    journal.state.syncing = true;
                    let delivery = delivery_mut(journal, &job.task.id, delivery.provider)?;
                    delivery.status = DeliveryStatus::Running;
                    delivery.attempts = delivery.attempts.saturating_add(1);
                    delivery.failure = None;
                    Ok(())
                })?;
                self.publish(services)?;
                let mut outcome = self.deliver(services, &job, delivery.provider).await;
                let stopped = matches!(&outcome, Err(CloudSyncError::Stopped));
                if outcome.is_err() {
                    cooling.insert(delivery.provider);
                }
                self.record_delivery(&job.task, delivery.provider, &mut outcome)?;
                if let Ok(Some(mut copy)) = outcome {
                    delivered = true;
                    if job.task.direction == Direction::Upload {
                        if let Some(others) = &mut convergence {
                            copy.merge(others).map_err(unreadable)?;
                        }
                        convergence = Some(copy);
                    }
                }
                self.publish(services)?;
                if stopped {
                    return Err(CloudSyncError::Stopped);
                }
            }
            // A cloud reached before another's edits came in still lacks them.
            if let Some(mut all) = convergence {
                let all = version(&mut all);
                self.0.journal.change(|journal| {
                    journal.enqueue(&all, Direction::Upload);
                    Ok(())
                })?;
            }
            // Capture edits made in flight and relay automatic pulls to other
            // providers. An explicit Pull never queues an upload.
            if delivered
                && (job.task.direction == Direction::Upload || !job.manual)
                && self.state()?.automatic
            {
                let latest = local_version(&services.backup).await?;
                self.0.journal.change(|journal| {
                    if self
                        .capture_at()
                        .is_some_and(|at| at > app_infra::clock::now())
                    {
                        // Applying the reply observed the in-flight edits too.
                        // Let the scheduled capture reconsider them after quiet.
                        journal.observed.clear();
                        return Ok(());
                    }
                    journal.enqueue(&latest, Direction::Upload);
                    Ok(())
                })?;
            }
        }
        self.0.journal.change(|journal| {
            let mut completed = 0;
            journal.jobs.reverse();
            journal.jobs.retain(|job| {
                if job
                    .task
                    .deliveries
                    .iter()
                    .all(|delivery| delivery.status == DeliveryStatus::Completed)
                {
                    completed += 1;
                    completed <= 10
                } else {
                    true
                }
            });
            journal.jobs.reverse();
            journal
                .state
                .versions
                .sort_by(|left, right| right.saved_at.cmp(&left.saved_at));
            Ok(())
        })
    }

    fn delivery_due(
        &self,
        job: &Job,
        delivery: &Delivery,
        cooling: &std::collections::HashSet<CloudProvider>,
        now: i64,
    ) -> Result<bool, CloudSyncError> {
        if delivery.status == DeliveryStatus::Completed
            || delivery.retry_at > now
            || cooling.contains(&delivery.provider)
        {
            return Ok(false);
        }
        self.0.journal.read(|journal| {
            let Some(provider) = journal
                .state
                .providers
                .iter()
                .find(|row| row.provider == delivery.provider && row.enabled)
            else {
                return false;
            };
            wants_delivery(job, delivery, provider)
        })
    }
}

// Scheduling and delivery must agree on which pending jobs can run.
fn wants_delivery(job: &Job, delivery: &Delivery, provider: &ProviderState) -> bool {
    job.manual
        || (provider.blocked.is_none()
            && (job.task.direction == Direction::Pull
                || delivery.attempts > 0
                || provider.synced_version.as_ref() != Some(&job.task.version)))
}

/// A failed request delays all automatic deliveries to that provider, including
/// a pull queued while an upload waits to retry. Other providers run normally.
pub(super) fn queue_due(
    journal: &Journal,
    now: chrono::DateTime<chrono::Utc>,
) -> Option<chrono::DateTime<chrono::Utc>> {
    journal
        .state
        .providers
        .iter()
        .filter(|row| row.enabled)
        .filter_map(|row| {
            let mut next = None;
            let mut retry = now;
            for job in &journal.jobs {
                for delivery in &job.task.deliveries {
                    if delivery.provider != row.provider
                        || delivery.status == DeliveryStatus::Completed
                    {
                        continue;
                    }
                    let at = chrono::DateTime::from_timestamp(delivery.retry_at, 0).unwrap_or(now);
                    if delivery.status == DeliveryStatus::Pending && delivery.failure.is_some() {
                        retry = retry.max(at);
                    }
                    if wants_delivery(job, delivery, row) {
                        next = Some(next.map_or(at, |earliest| at.min(earliest)));
                    }
                }
            }
            next.map(|at| at.max(retry))
        })
        .min()
}
