//! When an account stops signing in altogether (`d/wkdrtx`): the school
//! answered a sign-in with 429, or sign-ins that submitted credentials kept
//! failing. Unlike the pause after a failure without a verdict, nobody lifts
//! these early, the person's Retry, Reload and Connect included: each would
//! send the password and code again into a school that is already limiting
//! the account, and its lockout rules are not published.
//!
//! Both are kept with the account's saved records (`store`), so a relaunch
//! does not reset them.

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

/// The cooldown after a 429 that named no `Retry-After`.
pub(crate) const RATE_LIMIT_DEFAULT: Duration = Duration::minutes(5);
/// The longest a `Retry-After` is followed: a value past it (a wrong clock,
/// a broken header) is taken as this.
pub(crate) const RATE_LIMIT_MAX: Duration = Duration::hours(24);
/// Sign-ins that submitted credentials and failed, counted over this window.
pub(crate) const FAILURE_WINDOW: Duration = Duration::minutes(10);
/// That many in the window stop the account's sign-ins.
pub(crate) const FAILURE_LIMIT: usize = 3;
/// For this long.
pub(crate) const FAILURE_COOLDOWN: Duration = Duration::minutes(10);

/// Why the account signs in no more until `until`.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub(crate) enum Cooldown {
    /// The school answered 429.
    RateLimited { until: DateTime<Utc> },
    /// `FAILURE_LIMIT` sign-ins that submitted credentials failed within
    /// `FAILURE_WINDOW`.
    TooManyAttempts { until: DateTime<Utc> },
}

impl Cooldown {
    pub(crate) fn until(self) -> DateTime<Utc> {
        match self {
            Self::RateLimited { until } | Self::TooManyAttempts { until } => until,
        }
    }

    pub(crate) fn active(self, now: DateTime<Utc>) -> bool {
        now < self.until()
    }

    /// The later of two cooldowns: one never shortens another.
    pub(crate) fn longer(self, other: Option<Self>) -> Self {
        match other {
            Some(other) if other.until() > self.until() => other,
            _ => self,
        }
    }
}

/// The end of a 429's cooldown from its `Retry-After` (delay seconds or an
/// HTTP date, RFC 9110 §10.2.3): `RATE_LIMIT_DEFAULT` without one or with
/// one that does not parse, never before `now` nor past `RATE_LIMIT_MAX`.
pub(crate) fn retry_after(value: Option<&str>, now: DateTime<Utc>) -> DateTime<Utc> {
    let value = value.map(str::trim).filter(|value| !value.is_empty());
    let until = match value {
        Some(value) => match value.parse::<i64>() {
            Ok(seconds) => Some(now + Duration::seconds(seconds.max(0))),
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

/// The sign-ins of an account that submitted credentials and failed, within
/// `FAILURE_WINDOW` (Unix seconds).
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub(crate) struct Failures(Vec<i64>);

impl Failures {
    /// Counts a failure at `now`; the cooldown it starts when it is the
    /// `FAILURE_LIMIT`th within the window.
    pub(crate) fn record(&mut self, now: DateTime<Utc>) -> Option<Cooldown> {
        let since = (now - FAILURE_WINDOW).timestamp();
        self.0.retain(|at| *at > since);
        self.0.push(now.timestamp());
        (self.0.len() >= FAILURE_LIMIT).then(|| {
            self.0.clear();
            Cooldown::TooManyAttempts {
                until: now + FAILURE_COOLDOWN,
            }
        })
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[cfg(test)]
#[path = "../tests/school_session__cooldown.rs"]
mod tests;
