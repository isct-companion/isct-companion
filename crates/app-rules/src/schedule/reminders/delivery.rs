//! What a phone's reminder scheduler should hold, against what it holds: which
//! reminders to show now, to register, to update and to cancel.
use crate::error::RuleError;
use crate::schedule::reminders::{
    notification_plan_with_tracked, open_assignment, NotificationItem, FIRED_TTL_SECONDS,
    REMINDER_GRACE_SECONDS,
};
use crate::schedule::school_reads::SchoolReads;
use crate::schedule::tasks::{assignment_state, AssignmentState};
use crate::workspace::records::{array, text};
use chrono::{DateTime, Duration, FixedOffset, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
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

#[derive(Clone, Debug, Deserialize, Serialize)]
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

/// What to do now, from the workspace's own reminders.
pub fn reconcile_workspace(
    logs: &DeliveryLogs,
    now: DateTime<FixedOffset>,
    facts: ReminderPortFacts,
    workspace: &Value,
    school: &SchoolReads,
) -> Result<Reconciliation, RuleError> {
    let tracked = logs
        .registrations
        .keys()
        .chain(logs.fired.keys())
        .map(String::as_str)
        .chain(facts.pending.iter().map(|item| item.key.as_str()))
        .collect();
    let candidates = notification_plan_with_tracked(
        workspace,
        school,
        now - Duration::seconds(REMINDER_GRACE_SECONDS),
        now + Duration::days(REGISTRATION_DAYS),
        &tracked,
    )?;
    let open_assignments = array(workspace, "assignments")
        .iter()
        .filter(|row| {
            open_assignment(row)
                && matches!(
                    assignment_state(row, now),
                    AssignmentState::Open | AssignmentState::Overdue
                )
        })
        .filter_map(|row| text(row, "id"))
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
    let cutoff = now - Duration::seconds(REMINDER_GRACE_SECONDS);
    let horizon = now + Duration::days(REGISTRATION_DAYS);
    let oldest = now - Duration::seconds(FIRED_TTL_SECONDS);
    let mut candidates = candidates
        .into_iter()
        .map(|item| Ok((due_at(&item)?, item)))
        .collect::<Result<Vec<_>, RuleError>>()?;
    // RFC 3339 strings can have different UTC offsets for the same instant.
    candidates
        .sort_unstable_by(|(a, item_a), (b, item_b)| a.cmp(b).then(item_a.key.cmp(&item_b.key)));
    let mut keys = BTreeSet::new();
    candidates.retain(|(_, item)| keys.insert(item.key.clone()));
    let planned: BTreeMap<_, _> = candidates
        .iter()
        .map(|(at, item)| (item.key.as_str(), *at))
        .collect();
    let pending: BTreeMap<_, _> = facts
        .pending
        .iter()
        .map(|item| (item.key.as_str(), item))
        .collect();
    let holds_request = |request: &&PendingReminder| request.state != PendingReminderState::Missing;
    let in_flight = |key: &str| pending.get(key).is_some_and(holds_request);
    let still_relevant = |key: &str| {
        planned.get(key).is_some_and(|at| *at >= cutoff)
            || assignment_id(key).is_some_and(|id| open_assignments.contains(id))
    };
    let DeliveryLogs {
        registrations,
        fired,
    } = logs;
    let mut updated_registrations = registrations.clone();
    let mut updated_fired = fired.clone();
    // Recover registrations that the platform accepted before Core received
    // the receipt. A new business time says nothing about an old request.
    for (&key, item) in &pending {
        updated_registrations.insert(key.to_owned(), item.at);
    }
    updated_fired.retain(|key, fired_at| {
        *fired_at >= oldest.timestamp_millis() || still_relevant(key) || in_flight(key)
    });

    // Valid elapsed requests still belong to the OS, even past grace.
    let elapsed_pending: BTreeSet<_> = pending
        .iter()
        .filter(|(_, request)| holds_request(request))
        .map(|(&key, _)| key)
        .filter(|key| {
            !updated_fired.contains_key(*key)
                && updated_registrations.get(*key).is_some_and(|at| {
                    *at <= now
                        && planned.get(key) == Some(at)
                        && (*at >= cutoff
                            || assignment_id(key).is_none_or(|id| open_assignments.contains(id)))
                })
        })
        .collect();
    let occupied = pending
        .values()
        .filter(|request| holds_request(request))
        .count();
    let budget = (facts.available_slots as usize).saturating_add(occupied - elapsed_pending.len());
    let mut plan = ReminderDeliveryPlan {
        deliver_now: Vec::new(),
        register: Vec::new(),
        update_pending: Vec::new(),
        cancel: Vec::new(),
        permission_needed: false,
    };
    let mut selected = BTreeSet::new();
    let mut prior_registrations = BTreeMap::new();
    let mut replan_after_cancel = BTreeSet::new();
    let mut first_selected = None;
    let mut overflow = None;
    for (at, item) in &candidates {
        if elapsed_pending.contains(item.key.as_str()) {
            if facts.can_update_elapsed_content && !same_content(pending[item.key.as_str()], item) {
                plan.update_pending.push(item.clone());
            }
            continue;
        }
        if !(cutoff..=horizon).contains(at) || updated_fired.contains_key(&item.key) {
            continue;
        }
        let previous = updated_registrations.get(&item.key).copied();
        if previous.is_some_and(|at| at <= now) {
            continue;
        }
        plan.permission_needed |= !facts.permitted;
        if *at <= now {
            if facts.permitted {
                if previous.is_some() {
                    replan_after_cancel.insert(item.key.clone());
                } else {
                    updated_fired.insert(item.key.clone(), now.timestamp_millis());
                    plan.deliver_now.push(item.clone());
                }
            }
        } else if facts.permitted && selected.len() == budget {
            overflow.get_or_insert(*at);
        } else {
            let current = previous == Some(*at);
            if facts.permitted || current {
                selected.insert(item.key.clone());
                first_selected.get_or_insert(*at);
            }
            let installed = current
                && pending.get(item.key.as_str()).is_some_and(|entry| {
                    entry.state == PendingReminderState::Pending && same_content(entry, item)
                });
            if facts.permitted && !installed {
                prior_registrations.insert(item.key.clone(), previous);
                // The process can exit after the OS accepts the request and
                // before we record its receipt. Until then either time can be
                // the one the OS delivered at.
                let earliest = previous.map_or(*at, |previous| previous.min(*at));
                updated_registrations.insert(item.key.clone(), earliest);
                plan.register.push(item.clone());
            }
        }
    }
    let registered_keys: BTreeSet<_> = registrations
        .keys()
        .map(String::as_str)
        .chain(pending.keys().copied())
        .collect();
    for key in registered_keys {
        if selected.contains(key) || elapsed_pending.contains(key) {
            continue;
        }
        if pending.contains_key(key) || updated_registrations.get(key).is_some_and(|at| *at > now) {
            plan.cancel.push(key.to_owned());
        }
    }
    updated_registrations.retain(|key, at| *at >= oldest || still_relevant(key) || in_flight(key));
    // Try refilling after the first selected request comes due. Elapsed
    // pending alarms never drive another wake on their own.
    let refill_at =
        overflow.map(|at| first_selected.map_or(at, |first| at.min(first + Duration::seconds(1))));
    Ok(Reconciliation {
        delivery: plan,
        logs: DeliveryLogs {
            registrations: updated_registrations,
            fired: updated_fired,
        },
        refill_at,
        replan_after_cancel,
        prior_registrations,
    })
}

fn assignment_id(key: &str) -> Option<&str> {
    key.strip_prefix("assignment:")?
        .rsplit_once(':')
        .map(|(id, _)| id)
}

fn same_content(request: &PendingReminder, item: &NotificationItem) -> bool {
    request.title == item.title && request.body == item.body && request.deep_link == item.deep_link
}
