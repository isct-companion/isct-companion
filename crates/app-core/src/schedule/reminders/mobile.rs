//! The phone's side of reminders: what Core handed the OS, kept on disk, and
//! the passes that bring the OS's requests in line with the plan.
use super::*;
use app_rules::schedule::reminders::delivery::{self, due_at, DeliveryLogs, Reconciliation};
pub use app_rules::schedule::reminders::delivery::{
    ReminderDeliveryPlan, ReminderPortFacts, ReminderReceipt,
};
use app_rules::schedule::reminders::NotificationItem;
#[cfg(feature = "mobile-reminders")]
use app_rules::schedule::reminders::REMINDER_FIELDS;
use app_rules::schedule::school_reads::SchoolReads;
#[cfg(feature = "mobile-reminders")]
use app_rules::workspace::changes::loaded_fields;
use std::collections::BTreeSet;

const REGISTRATION_LOG: &str = "reminders-registered.json";

pub trait ReminderPort: Send + Sync {
    fn facts(
        &self,
    ) -> futures_util::future::BoxFuture<'_, Result<ReminderPortFacts, ReminderError>>;
    fn apply(
        &self,
        plan: ReminderDeliveryPlan,
    ) -> futures_util::future::BoxFuture<'_, Result<ReminderReceipt, ReminderError>>;
}

struct DeliveryHistory<'a> {
    registration_path: &'a Path,
    fired_path: &'a Path,
    logs: DeliveryLogs,
}

impl<'a> DeliveryHistory<'a> {
    fn read(registration_path: &'a Path, fired_path: &'a Path) -> Result<Self, ReminderError> {
        Ok(Self {
            registration_path,
            fired_path,
            logs: DeliveryLogs {
                registrations: read_registrations(registration_path)?,
                fired: read_fired(fired_path)?,
            },
        })
    }

    /// Writes the logs `plan` leaves, where they changed.
    fn keep(&self, plan: Reconciliation) -> Result<Reconciliation, ReminderError> {
        if plan.logs.fired != self.logs.fired {
            write_fired(self.fired_path, &plan.logs.fired)?;
        }
        if plan.logs.registrations != self.logs.registrations {
            write_history(self.registration_path, &plan.logs.registrations)?;
        }
        Ok(plan)
    }
}

fn reconcile_workspace(
    history: DeliveryHistory<'_>,
    now: DateTime<FixedOffset>,
    facts: ReminderPortFacts,
    workspace: &Value,
    school: &SchoolReads,
) -> Result<Reconciliation, ReminderError> {
    history.keep(delivery::reconcile_workspace(
        &history.logs,
        now,
        facts,
        workspace,
        school,
    )?)
}

#[cfg(test)]
fn plan_delivery(
    history: DeliveryHistory<'_>,
    now: DateTime<FixedOffset>,
    facts: ReminderPortFacts,
    candidates: Vec<NotificationItem>,
    open_assignments: &BTreeSet<&str>,
) -> Result<Reconciliation, ReminderError> {
    history.keep(delivery::plan_delivery(
        &history.logs,
        now,
        facts,
        candidates,
        open_assignments,
    )?)
}

struct Confirmation {
    retry: bool,
    replan: bool,
}

#[cfg(feature = "mobile-reminders")]
impl ReminderService {
    pub(crate) fn mobile_port(&self) -> Option<Arc<dyn ReminderPort>> {
        self.0.mobile_port.lock().ok()?.clone()
    }

    pub(crate) fn attach_mobile(&self, port: Arc<dyn ReminderPort>) -> Result<(), ReminderError> {
        *self.0.mobile_port.lock().map_err(|_| stopped())? = Some(port);
        self.mobile_changed();
        Ok(())
    }

    pub(crate) fn mobile_changed(&self) -> bool {
        if self.mobile_port().is_some() {
            self.plan_next(crate::clock::now());
            return true;
        }
        false
    }

    pub(crate) async fn reconcile_mobile(
        &self,
        port: Arc<dyn ReminderPort>,
    ) -> Result<(), ReminderError> {
        let service = self.clone();
        self.0
            .tasks
            .run(async move {
                let _permit = service.0.pass.acquire().await.map_err(|_| stopped())?;
                // Replace the expired deadline before awaiting the OS. A workspace
                // change during this pass can bring the next one forward.
                service.plan_next(crate::clock::now() + Duration::hours(LOOKAHEAD_HOURS));
                let result = service.apply_mobile_pass(port).await;
                if !matches!(result, Ok(false)) {
                    service.bring_next_forward(crate::clock::now() + Duration::minutes(1));
                }
                result.map(|_| ())
            })
            .await?
    }

    async fn apply_mobile_pass(&self, port: Arc<dyn ReminderPort>) -> Result<bool, ReminderError> {
        let (confirmation, refill_at) = self.apply_mobile_round(&port).await?;
        let (confirmation, refill_at) = if confirmation.replan {
            // The old future request has been cancelled. Read again at the
            // actual time of the receipt, since grace can expire meanwhile.
            self.apply_mobile_round(&port).await?
        } else {
            (confirmation, refill_at)
        };
        if let Some(at) = refill_at {
            self.bring_next_forward(at);
        }
        Ok(confirmation.retry || confirmation.replan)
    }

    async fn apply_mobile_round(
        &self,
        port: &Arc<dyn ReminderPort>,
    ) -> Result<(Confirmation, Option<DateTime<Utc>>), ReminderError> {
        let facts = port.facts().await?;
        let service = self.clone();
        let plan =
            blocking(move || service.reconcile(crate::clock::now().fixed_offset(), facts)).await?;
        let receipt = port.apply(plan.delivery.clone()).await?;
        let receipt_at = crate::clock::now();
        let refill_at = plan.refill_at;
        let service = self.clone();
        let confirmation = blocking(move || service.confirm(&plan, receipt, receipt_at)).await?;
        Ok((confirmation, refill_at))
    }

    fn bring_next_forward(&self, at: DateTime<Utc>) {
        if let Ok(mut next) = self.0.next.lock() {
            *next = Some(next.map_or(at, |next| next.min(at)));
        }
    }

    fn registration_path(&self) -> PathBuf {
        self.0.store.paths().local(REGISTRATION_LOG)
    }

    fn reconcile(
        &self,
        now: DateTime<FixedOffset>,
        facts: ReminderPortFacts,
    ) -> Result<Reconciliation, ReminderError> {
        let fields = loaded_fields(REMINDER_FIELDS.iter().copied());
        let (workspace, school, _) = self.0.store.view(&fields)?;
        let registration_path = self.registration_path();
        let history = DeliveryHistory::read(&registration_path, &self.0.fired_path)?;
        reconcile_workspace(history, now, facts, &workspace, &school)
    }

    fn confirm(
        &self,
        plan: &Reconciliation,
        receipt: ReminderReceipt,
        now: DateTime<Utc>,
    ) -> Result<Confirmation, ReminderError> {
        confirm_delivery(
            &self.registration_path(),
            &self.0.fired_path,
            now,
            plan,
            receipt,
        )
    }
}

#[cfg(feature = "mobile-reminders")]
fn stopped() -> ReminderError {
    crate::runtime_tasks::RuntimeTaskError::Stopped.into()
}

#[cfg(feature = "mobile-reminders")]
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, ReminderError> + Send + 'static,
) -> Result<T, ReminderError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(crate::runtime_tasks::RuntimeTaskError::from)?
}

fn read_registrations(path: &Path) -> Result<BTreeMap<String, DateTime<Utc>>, ReminderError> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|error| ReminderError::Storage(error.to_string())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(error) => Err(ReminderError::Storage(error.to_string())),
    }
}

fn confirm_delivery(
    registration_path: &Path,
    fired_path: &Path,
    now: DateTime<Utc>,
    reconciliation: &Reconciliation,
    receipt: ReminderReceipt,
) -> Result<Confirmation, ReminderError> {
    let plan = &reconciliation.delivery;
    if !receipt.failed_deliveries.is_empty() {
        let failed: BTreeSet<_> = receipt.failed_deliveries.iter().collect();
        let mut fired = read_fired(fired_path)?;
        for item in &plan.deliver_now {
            if failed.contains(&item.key) {
                fired.remove(&item.key);
            }
        }
        write_fired(fired_path, &fired)?;
    }

    let mut registrations = read_registrations(registration_path)?;
    let mut changed = false;
    let cancelled: BTreeSet<_> = receipt.cancelled.iter().collect();
    let mut replan = false;
    for key in plan.cancel.iter().filter(|key| cancelled.contains(key)) {
        // An alarm can fire while the cancellation travels to the OS. Keep
        // ownership when the due instant passed before we got its receipt.
        if registrations.get(key).is_some_and(|at| *at > now) {
            registrations.remove(key);
            changed = true;
            replan |= reconciliation.replan_after_cancel.contains(key);
        }
    }
    let registered: BTreeSet<_> = receipt.registered.iter().collect();
    for item in &plan.register {
        let at = if registered.contains(&item.key) {
            Some(due_at(item)?)
        } else {
            reconciliation.prior_registrations[&item.key]
        };
        if let Some(at) = at {
            changed |= registrations.insert(item.key.clone(), at) != Some(at);
        } else {
            changed |= registrations.remove(&item.key).is_some();
        }
    }
    if changed {
        write_history(registration_path, &registrations)?;
    }
    let updated: BTreeSet<_> = receipt.updated_pending.iter().collect();
    Ok(Confirmation {
        retry: !receipt.failed_deliveries.is_empty()
            || plan
                .register
                .iter()
                .any(|item| !registered.contains(&item.key))
            || plan
                .update_pending
                .iter()
                .any(|item| !updated.contains(&item.key))
            || plan.cancel.iter().any(|key| !cancelled.contains(key)),
        replan,
    })
}

#[cfg(test)]
#[path = "../../tests/schedule__mobile_reminders.rs"]
mod tests;
