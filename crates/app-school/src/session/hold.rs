//! When an account signs in again (`d/wkdrtx`): the one "no sign-in before"
//! of the account, and the failures that add up to one.
//!
//! An ordinary hold follows a sign-in without a verdict; the person's Retry
//! or Connect goes through it. A firm one nobody goes through, the person
//! included: the school answered 429, or sign-ins that submitted credentials
//! kept failing, and each more would send the password and code into a
//! school that is already limiting the account. Extic locks an account after
//! repeated failures and answers 401 for it, the same as for a wrong password.
//!
//! Both are kept with the account's saved session (`store`) once credentials
//! went out or the school answered 429, so a relaunch does not reset them; a
//! sign-out does.

use super::{SchoolSessions, SchoolSignInProblem, SchoolSignInProblemKind as Kind};
use crate::session::auth::SchoolAuthProfile;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

pub(crate) const RATE_LIMIT_DEFAULT: Duration = Duration::minutes(5);
/// The longest a `Retry-After` is followed: a value past it (a wrong clock,
/// a broken header) is taken as this.
pub(crate) const RATE_LIMIT_MAX: Duration = Duration::hours(24);
/// `FAILURE_LIMIT` sign-ins that submitted credentials and failed within this
/// window stop the account's sign-ins for `FAILURE_HOLD`.
pub(crate) const FAILURE_WINDOW: Duration = Duration::minutes(10);
pub(crate) const FAILURE_LIMIT: usize = 3;
pub(crate) const FAILURE_HOLD: Duration = Duration::minutes(10);

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Hold {
    pub(crate) until: DateTime<Utc>,
    pub(crate) problem: SchoolSignInProblem,
}

impl Hold {
    pub(crate) fn rate_limited(until: DateTime<Utc>) -> Self {
        Self {
            until,
            problem: SchoolSignInProblem {
                kind: Kind::RateLimited,
                message: "the school limits sign-ins (HTTP 429)".into(),
            },
        }
    }

    /// Whether nobody goes through it, the person's Retry and Connect
    /// included.
    pub(crate) fn firm(&self) -> bool {
        self.problem.kind.holds_firm()
    }

    pub(crate) fn active(&self, now: DateTime<Utc>) -> bool {
        now < self.until
    }

    /// The one that counts of this and `other`: a firm one before an
    /// ordinary one, then the later. Neither ever shortens the other.
    pub(crate) fn or_stronger(self, other: Option<Self>) -> Self {
        match other {
            Some(other) if (other.firm(), other.until) > (self.firm(), self.until) => other,
            _ => self,
        }
    }
}

/// The end of a 429's hold from its `Retry-After` (delay seconds or an HTTP
/// date, RFC 9110 §10.2.3): `RATE_LIMIT_DEFAULT` without one or with one
/// that does not parse, never before `now` nor past `RATE_LIMIT_MAX`.
pub(crate) fn retry_after(value: Option<&str>, now: DateTime<Utc>) -> DateTime<Utc> {
    let value = value.map(str::trim).filter(|value| !value.is_empty());
    let until = match value {
        Some(value) => match value.parse::<i64>() {
            Ok(seconds) => {
                Some(now + Duration::seconds(seconds.clamp(0, RATE_LIMIT_MAX.num_seconds())))
            }
            Err(_) => DateTime::parse_from_rfc2822(value)
                .ok()
                .map(|at| at.with_timezone(&Utc)),
        },
        None => None,
    };
    until
        .unwrap_or(now + RATE_LIMIT_DEFAULT)
        .clamp(now, now + RATE_LIMIT_MAX)
}

/// When the account's sign-ins that submitted credentials failed, within
/// `FAILURE_WINDOW` (Unix seconds). A sign-in the school accepts empties it.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub(crate) struct Failures(Vec<i64>);

impl Failures {
    /// Counts a failure at `now`; the hold it starts when it is the
    /// `FAILURE_LIMIT`th within the window.
    pub(crate) fn record(&mut self, now: DateTime<Utc>) -> Option<Hold> {
        let since = (now - FAILURE_WINDOW).timestamp();
        self.0.retain(|at| *at > since);
        self.0.push(now.timestamp());
        (self.0.len() >= FAILURE_LIMIT).then(|| {
            self.0.clear();
            Hold {
                until: now + FAILURE_HOLD,
                problem: SchoolSignInProblem {
                    kind: Kind::TooManyAttempts,
                    message: "sign-ins that submitted credentials failed too often".into(),
                },
            }
        })
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl SchoolSessions {
    pub(crate) fn held_firm(&self, profile: SchoolAuthProfile) -> Option<Hold> {
        self.0.account(profile).identity.held_firm()
    }

    /// Until when nobody signs `profile` in, the person included.
    pub fn blocked_until(&self, profile: SchoolAuthProfile) -> Option<DateTime<Utc>> {
        self.held_firm(profile).map(|hold| hold.until)
    }

    /// When the earliest hold on an account's sign-ins ends; the
    /// `PlanEngine` calls [`Self::lift_holds`] then.
    pub fn next_hold_end(&self) -> Option<DateTime<Utc>> {
        self.0
            .accounts
            .iter()
            .filter_map(|account| account.identity.hold_end())
            .min()
    }

    pub fn lift_holds(&self) {
        let mut changed = false;
        for account in &self.0.accounts {
            changed |= account.identity.lift_hold();
        }
        if changed {
            self.0.changed();
            self.0.publish();
        }
    }
}
