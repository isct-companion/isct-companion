//! What a phone's reminder scheduler should hold, against what it holds: which
//! reminders to show now, to register, to update and to cancel.
use crate::error::RuleError;
use crate::schedule::reminders::{
    notification_plan_with_tracked, open_assignment, NotificationItem, FIRED_TTL_SECONDS,
    REMINDER_GRACE_SECONDS,
};
use crate::schedule::school_reads::SchoolReads;
use crate::schedule::tasks::{assignment_state, AssignmentState};
use crate::workspace::contracts::Workspace;
use crate::workspace::rows;
use chrono::{DateTime, Duration, FixedOffset, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const REGISTRATION_DAYS: i64 = 7;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingReminder {
    pub key: String,
    pub at: DateTime<Utc>,
    pub title: String,
    pub body: String,
    pub deep_link: String,
    pub state: PendingReminderState,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PendingReminderState {
    Pending,
    NeedsRefresh,
    /// A confirmed registration is still recorded on the device, but the
    /// OS discarded the request. It no longer uses a slot.
    Missing,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReminderPortFacts {
    pub permitted: bool,
    /// Free slots, excluding all requests already pending on the device.
    pub available_slots: u32,
    /// Whether content can change while keeping the original OS trigger.
    pub can_update_elapsed_content: bool,
    pub pending: Vec<PendingReminder>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReminderDeliveryPlan {
    pub deliver_now: Vec<NotificationItem>,
    pub register: Vec<NotificationItem>,
    /// A past-due request still held by the OS can need fresher content.
    pub update_pending: Vec<NotificationItem>,
    pub cancel: Vec<String>,
    pub permission_needed: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReminderReceipt {
    /// A returned receipt accounts for every registration attempt. When no
    /// receipt arrives, any attempted registration can have reached the OS.
    pub registered: Vec<String>,
    pub updated_pending: Vec<String>,
    pub cancelled: Vec<String>,
    /// Confirmed failures only. An interrupted callback can have posted a
    /// notification whose result Core never received.
    pub failed_deliveries: Vec<String>,
}

/// What Core remembers of the reminders it handed over, by their keys.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeliveryLogs {
    /// When each request the OS took is due.
    pub registrations: BTreeMap<String, DateTime<Utc>>,
    /// When each reminder was shown, in milliseconds.
    pub fired: BTreeMap<String, i64>,
}

#[derive(Default)]
pub struct Reconciliation {
    pub delivery: ReminderDeliveryPlan,
    /// The logs as they are to be kept before the OS is asked.
    pub logs: DeliveryLogs,
    pub refill_at: Option<DateTime<Utc>>,
    pub replan_after_cancel: BTreeSet<String>,
    pub prior_registrations: BTreeMap<String, Option<DateTime<Utc>>>,
}

pub fn due_at(item: &NotificationItem) -> Result<DateTime<Utc>, RuleError> {
    DateTime::parse_from_rfc3339(&item.at)
        .map(|at| at.with_timezone(&Utc))
        .map_err(|error| RuleError::Compatibility(error.to_string()))
}

pub fn reconcile_workspace(
    logs: &DeliveryLogs,
    now: DateTime<FixedOffset>,
    facts: ReminderPortFacts,
    workspace: &Workspace,
    school: &SchoolReads,
) -> Result<Reconciliation, RuleError> {
    let logged = logs.registrations.keys().chain(logs.fired.keys());
    let held = facts.pending.iter().map(|item| item.key.as_str());
    let tracked = logged.map(String::as_str).chain(held).collect();
    let candidates = notification_plan_with_tracked(
        workspace,
        school,
        now - Duration::seconds(REMINDER_GRACE_SECONDS),
        now + Duration::days(REGISTRATION_DAYS),
        &tracked,
    )?;

    let open_assignments = rows::visible(&workspace.assignments)
        .filter(|row| {
            let state = assignment_state(row, now);
            open_assignment(row)
                && matches!(state, AssignmentState::Open | AssignmentState::Overdue)
        })
        .map(|row| row.meta.id.as_str())
        .collect();
    plan_delivery(logs, now, facts, candidates.items, &open_assignments)
}

pub fn plan_delivery(
    logs: &DeliveryLogs,
    now: DateTime<FixedOffset>,
    facts: ReminderPortFacts,
    candidates: Vec<NotificationItem>,
    open_assignments: &BTreeSet<&str>,
) -> Result<Reconciliation, RuleError> {
    let now = now.to_utc();
    let horizon = now + Duration::days(REGISTRATION_DAYS);
    let candidates = distinct_by_time(candidates)?;
    let planned = candidates.iter().map(|(at, item)| (item.key.as_str(), *at));
    let pending = facts.pending.iter().map(|item| (item.key.as_str(), item));
    let known = KnownReminders {
        now,
        cutoff: now - Duration::seconds(REMINDER_GRACE_SECONDS),
        oldest: now - Duration::seconds(FIRED_TTL_SECONDS),
        planned: planned.collect(),
        pending: pending.collect(),
        open_assignments,
    };

    let mut pass = DeliveryPass::new(&known, logs, &facts);
    for (at, item) in &candidates {
        if pass.elapsed.contains(item.key.as_str()) {
            pass.update_elapsed(item);
        } else if (known.cutoff..=horizon).contains(at)
            && !pass.result.logs.fired.contains_key(&item.key)
        {
            pass.deliver_or_register(*at, item);
        }
    }
    pass.cancel_the_rest();
    pass.forget_old_registrations();
    pass.result.refill_at = pass.refill_at();
    Ok(pass.result)
}

/// The candidates in the order they are due, the first of each key.
fn distinct_by_time(
    candidates: Vec<NotificationItem>,
) -> Result<Vec<(DateTime<Utc>, NotificationItem)>, RuleError> {
    // RFC 3339 strings can have different UTC offsets for the same instant.
    let mut candidates = candidates
        .into_iter()
        .map(|item| Ok((due_at(&item)?, item)))
        .collect::<Result<Vec<_>, RuleError>>()?;
    candidates
        .sort_unstable_by(|(a, item_a), (b, item_b)| a.cmp(b).then(item_a.key.cmp(&item_b.key)));
    let mut keys = BTreeSet::new();
    candidates.retain(|(_, item)| keys.insert(item.key.clone()));
    Ok(candidates)
}

/// What a pass goes by: the reminders due now by the person's records, and the
/// requests the OS holds.
struct KnownReminders<'a> {
    now: DateTime<Utc>,
    /// A reminder due earlier is not shown any more.
    cutoff: DateTime<Utc>,
    /// What the logs keep goes back this far.
    oldest: DateTime<Utc>,
    planned: BTreeMap<&'a str, DateTime<Utc>>,
    pending: BTreeMap<&'a str, &'a PendingReminder>,
    open_assignments: &'a BTreeSet<&'a str>,
}

impl<'a> KnownReminders<'a> {
    fn requests(&self) -> impl Iterator<Item = &'a str> + '_ {
        let held = self.pending.iter().filter(|(_, item)| item.is_held());
        held.map(|(&key, _)| key)
    }

    fn in_flight(&self, key: &str) -> bool {
        self.pending.get(key).is_some_and(|item| item.is_held())
    }

    fn still_relevant(&self, key: &str) -> bool {
        self.planned.get(key).is_some_and(|at| *at >= self.cutoff)
            || assignment_id(key).is_some_and(|id| self.open_assignments.contains(id))
    }

    /// Whether a request due `at` came due and is still the one to show. It
    /// still belongs to the OS, even past grace.
    fn is_elapsed(&self, key: &str, at: DateTime<Utc>) -> bool {
        at <= self.now
            && self.planned.get(key) == Some(&at)
            && (at >= self.cutoff
                || assignment_id(key).is_none_or(|id| self.open_assignments.contains(id)))
    }
}

/// One pass over the candidates, and what it leaves for the OS and the logs.
struct DeliveryPass<'a> {
    known: &'a KnownReminders<'a>,
    facts: &'a ReminderPortFacts,
    /// How many requests the OS can hold for reminders still to come.
    budget: usize,
    /// The keys of the requests that came due and wait in the OS.
    elapsed: BTreeSet<&'a str>,
    selected: BTreeSet<&'a str>,
    first_selected: Option<DateTime<Utc>>,
    /// When the first reminder without a slot is due.
    overflow: Option<DateTime<Utc>>,
    result: Reconciliation,
}

impl<'a> DeliveryPass<'a> {
    fn new(
        known: &'a KnownReminders<'a>,
        logs: &DeliveryLogs,
        facts: &'a ReminderPortFacts,
    ) -> Self {
        let mut logs = logs.clone();
        // Recover registrations that the platform accepted before Core received
        // the receipt. A new business time says nothing about an old request.
        for (&key, item) in &known.pending {
            logs.registrations.insert(key.to_owned(), item.at);
        }
        let oldest = known.oldest.timestamp_millis();
        logs.fired.retain(|key, fired_at| {
            *fired_at >= oldest || known.still_relevant(key) || known.in_flight(key)
        });

        let elapsed: BTreeSet<_> = known
            .requests()
            .filter(|&key| {
                let registered = logs.registrations.get(key);
                !logs.fired.contains_key(key)
                    && registered.is_some_and(|at| known.is_elapsed(key, *at))
            })
            .collect();
        let occupied = known.requests().count() - elapsed.len();
        Self {
            known,
            facts,
            budget: (facts.available_slots as usize).saturating_add(occupied),
            elapsed,
            selected: BTreeSet::new(),
            first_selected: None,
            overflow: None,
            result: Reconciliation {
                logs,
                ..Reconciliation::default()
            },
        }
    }

    /// Gives a request that came due fresher content where the OS lets it.
    fn update_elapsed(&mut self, item: &NotificationItem) {
        let request = self.known.pending[item.key.as_str()];
        if self.facts.can_update_elapsed_content && !request.shows(item) {
            self.result.delivery.update_pending.push(item.clone());
        }
    }

    fn deliver_or_register(&mut self, at: DateTime<Utc>, item: &'a NotificationItem) {
        let previous = self.result.logs.registrations.get(&item.key).copied();
        if previous.is_some_and(|at| at <= self.known.now) {
            return;
        }
        self.result.delivery.permission_needed |= !self.facts.permitted;
        if at > self.known.now {
            return self.register(at, item, previous);
        }
        if !self.facts.permitted {
            return;
        }
        if previous.is_some() {
            self.result.replan_after_cancel.insert(item.key.clone());
        } else {
            let shown_at = self.known.now.timestamp_millis();
            self.result.logs.fired.insert(item.key.clone(), shown_at);
            self.result.delivery.deliver_now.push(item.clone());
        }
    }

    /// Keeps the request the OS holds for `item`, or asks for one, while there
    /// is a slot.
    fn register(
        &mut self,
        at: DateTime<Utc>,
        item: &'a NotificationItem,
        previous: Option<DateTime<Utc>>,
    ) {
        let permitted = self.facts.permitted;
        if permitted && self.selected.len() == self.budget {
            self.overflow.get_or_insert(at);
            return;
        }
        let current = previous == Some(at);
        if permitted || current {
            self.selected.insert(&item.key);
            self.first_selected.get_or_insert(at);
        }
        let request = self.known.pending.get(item.key.as_str());
        let installed = request
            .is_some_and(|held| held.state == PendingReminderState::Pending && held.shows(item));
        if permitted && !(current && installed) {
            self.result
                .prior_registrations
                .insert(item.key.clone(), previous);
            // The process can exit after the OS accepts the request and
            // before we record its receipt. Until then either time can be
            // the one the OS delivered at.
            let earliest = previous.map_or(at, |previous| previous.min(at));
            self.result
                .logs
                .registrations
                .insert(item.key.clone(), earliest);
            self.result.delivery.register.push(item.clone());
        }
    }

    /// Cancels every request the OS may hold that this pass did not keep.
    fn cancel_the_rest(&mut self) {
        for (key, at) in &self.result.logs.registrations {
            let key = key.as_str();
            if self.selected.contains(key) || self.elapsed.contains(key) {
                continue;
            }
            if self.known.pending.contains_key(key) || *at > self.known.now {
                self.result.delivery.cancel.push(key.to_owned());
            }
        }
    }

    fn forget_old_registrations(&mut self) {
        let known = self.known;
        self.result.logs.registrations.retain(|key, at| {
            *at >= known.oldest || known.still_relevant(key) || known.in_flight(key)
        });
    }

    /// Try refilling after the first selected request comes due. Elapsed
    /// pending alarms never drive another wake on their own.
    fn refill_at(&self) -> Option<DateTime<Utc>> {
        let overflow = self.overflow?;
        let first = self.first_selected.map(|at| at + Duration::seconds(1));
        Some(first.map_or(overflow, |first| overflow.min(first)))
    }
}

impl PendingReminder {
    fn is_held(&self) -> bool {
        self.state != PendingReminderState::Missing
    }

    fn shows(&self, item: &NotificationItem) -> bool {
        self.title == item.title && self.body == item.body && self.deep_link == item.deep_link
    }
}

fn assignment_id(key: &str) -> Option<&str> {
    key.strip_prefix("assignment:")?
        .rsplit_once(':')
        .map(|(id, _)| id)
}
