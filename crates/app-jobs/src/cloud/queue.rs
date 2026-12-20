//! Works through the journal's queue, and decides which of its deliveries are
//! due and when the next one is.
use super::{
    journal::{delivery_mut, version, Job, Journal},
    snapshot, CloudProvider, CloudServices, CloudSync, CloudSyncError, Delivery, DeliveryStatus,
    Direction,
};
use app_rules::merge::cloud;

impl CloudSync {
    pub(super) async fn run_queue(&self, services: &CloudServices) -> Result<(), CloudSyncError> {
        self.finish_apply(services).await?;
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
        for mut job in jobs {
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
            if job.task.direction == Direction::Upload {
                let providers = self
                    .state()?
                    .providers
                    .into_iter()
                    .filter(|provider| {
                        provider.enabled
                            && (job.manual || provider.blocked.is_none())
                            && !cooling.contains(&provider.provider)
                    })
                    .collect::<Vec<_>>();
                for provider in providers {
                    if let Ok(Some(remote)) = self
                        .remote(
                            services.transport.read_workspace(provider.provider),
                            CloudSyncError::Interrupted,
                        )
                        .await
                    {
                        job.document = cloud::merge(&job.document, &remote);
                    }
                }
                job.task.version = version(&job.document)?;
                self.0.journal.change(|journal| {
                    let saved = journal
                        .jobs
                        .iter_mut()
                        .find(|saved| saved.task.id == job.task.id)
                        .ok_or_else(|| CloudSyncError::Storage("Sync task missing".into()))?;
                    saved.document = job.document.clone();
                    saved.task.version = job.task.version.clone();
                    Ok(())
                })?;
            }
            let mut convergence = job.document.clone();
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
                let outcome = self.deliver(services, &job, delivery.provider).await;
                if let Ok(Some((document, _))) = &outcome {
                    delivered = true;
                    convergence = cloud::merge(&convergence, document);
                }
                let stopped = matches!(&outcome, Err(CloudSyncError::Stopped));
                if outcome.is_err() {
                    cooling.insert(delivery.provider);
                }
                self.record_delivery(&job.task, delivery.provider, outcome)?;
                self.publish(services)?;
                if stopped {
                    return Err(CloudSyncError::Stopped);
                }
            }
            if delivered && job.task.direction == Direction::Upload {
                self.0
                    .journal
                    .change(|journal| journal.enqueue(convergence, Direction::Upload))?;
                if self.state()?.automatic {
                    let latest = snapshot(&services.backup).await?;
                    self.0
                        .journal
                        .change(|journal| journal.enqueue(latest, Direction::Upload))?;
                }
            }
            // An automatic pull that finds this device ahead of a cloud copy
            // (edits from a build that could not reach it) queues the upload;
            // the hourly limit still applies. An explicit Pull never uploads.
            if delivered
                && job.task.direction == Direction::Pull
                && !job.manual
                && self.state()?.automatic
            {
                let latest = snapshot(&services.backup).await?;
                self.0
                    .journal
                    .change(|journal| journal.enqueue(latest, Direction::Upload))?;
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
            // A newer build's copy waits for an update; only a sync the
            // person starts reads it again.
            if provider.blocked.is_some() {
                return job.manual;
            }
            job.task.direction == Direction::Pull
                || job.manual
                || delivery.attempts > 0
                || (provider.synced_version.as_ref() != Some(&job.task.version)
                    && journal.upload_due(delivery.provider, app_infra::clock::now()))
        })
    }
}

/// When the queue next has a delivery to run: now for one due, else the
/// earliest retry or hourly upload a pending delivery waits for.
pub(super) fn queue_due(
    journal: &Journal,
    now: chrono::DateTime<chrono::Utc>,
) -> Option<chrono::DateTime<chrono::Utc>> {
    let mut next: Option<chrono::DateTime<chrono::Utc>> = None;
    let mut consider = |at: chrono::DateTime<chrono::Utc>| {
        next = Some(next.map_or(at, |next| next.min(at)));
    };
    for job in &journal.jobs {
        for delivery in &job.task.deliveries {
            if delivery.status == DeliveryStatus::Completed {
                continue;
            }
            let Some(provider) = journal
                .state
                .providers
                .iter()
                .find(|row| row.provider == delivery.provider && row.enabled)
            else {
                continue;
            };
            if provider.blocked.is_some() && !job.manual {
                continue;
            }
            if delivery.retry_at > now.timestamp() {
                if let Some(at) = chrono::DateTime::from_timestamp(delivery.retry_at, 0) {
                    consider(at);
                }
            } else if job.task.direction == Direction::Pull || job.manual || delivery.attempts > 0 {
                consider(now);
            } else if provider.synced_version.as_ref() != Some(&job.task.version) {
                consider(
                    journal
                        .upload_due_at(delivery.provider)
                        .unwrap_or(now)
                        .max(now),
                );
            }
        }
    }
    next
}
