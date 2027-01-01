//! How often on-demand connecting may sign in by itself, and when it gives up.

use super::{VpnError, VpnState};
use crate::session::CampusVpnError;
use chrono::{DateTime, Duration, Utc};

/// A tunnel up this long proves the sign-in works; the counts restart. It
/// must stay shorter than the helper's idle disconnect (15 minutes), or every
/// tunnel ended for being idle would count as one that did not last.
pub(super) const STABLE_MINUTES: i64 = 3;

/// Logins the school accepted whose tunnel did not last, in a row, before
/// on-demand connecting gives up rather than keep posting the password.
pub(super) const MAX_SPENT: u32 = 6;

/// Sign-ins on-demand connecting starts by itself within an hour, at most.
/// Something that touches the campus network every few minutes would
/// otherwise sign in each time the idle tunnel ends, which the school would
/// see as a login storm. A press is never held back.
const HOURLY_LOGINS: usize = 6;

/// The sign-ins on-demand connecting made on its own,
/// which must not keep posting a password that cannot work.
#[derive(Clone, Debug, Default)]
pub(super) struct Attempts {
    /// Failed or short-lived reconnects in a row, for the wait between them.
    failures: u32,
    /// Of those, the ones that posted the password and got a session.
    spent: u32,
    retry_at: Option<DateTime<Utc>>,
    up_since: Option<DateTime<Utc>>,
    /// When the sign-ins of the last hour started.
    logins: Vec<DateTime<Utc>>,
}

impl Attempts {
    /// The next attempt waits longer the more have failed: 1, 2, then 5 min.
    fn back_off(&mut self, now: DateTime<Utc>) {
        self.failures += 1;
        let minutes = match self.failures {
            1 => 1,
            2 => 2,
            _ => 5,
        };
        self.retry_at = Some(now + Duration::minutes(minutes));
    }

    pub(super) fn due(&self, now: DateTime<Utc>) -> bool {
        self.retry_at.is_none_or(|at| now >= at) && self.paused_until(now).is_none()
    }

    /// While the hour's sign-ins are spent, when the next one may start.
    pub(super) fn paused_until(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        let hour = Duration::hours(1);
        let recent: Vec<_> = self.logins.iter().filter(|at| now - **at < hour).collect();
        (recent.len() >= HOURLY_LOGINS).then(|| *recent[recent.len() - HOURLY_LOGINS] + hour)
    }

    pub(super) fn login(&mut self, now: DateTime<Utc>) {
        self.logins.retain(|at| now - *at < Duration::hours(1));
        self.logins.push(now);
    }

    /// A tunnel seen up at `now`: one up this long proves the sign-in works.
    pub(super) fn up(&mut self, now: DateTime<Utc>) {
        let since = *self.up_since.get_or_insert(now);
        if now - since >= Duration::minutes(STABLE_MINUTES) {
            *self = Self {
                up_since: Some(since),
                logins: std::mem::take(&mut self.logins),
                ..Self::default()
            };
        }
    }

    /// A sign-in of its own finished as `state`. A tunnel that came up still
    /// counts until it lasts: one that dies at once must not loop on the
    /// password. `Err` is the code to stop with.
    pub(super) fn finished(
        &mut self,
        state: &VpnState,
        now: DateTime<Utc>,
    ) -> Result<(), &'static str> {
        match state {
            VpnState::Error(error) if hopeless(error) => return Err(error.code()),
            VpnState::Connected { .. } | VpnState::Error(VpnError::Tunnel(_)) => {
                self.spent += 1;
                if self.spent >= MAX_SPENT {
                    return Err(VpnError::Tunnel(String::new()).code());
                }
            }
            // Offline or the school not answering: no password was accepted,
            // so this only waits.
            _ => {}
        }
        if matches!(state, VpnState::Connected { .. }) {
            self.up_since = Some(now);
        }
        self.back_off(now);
        Ok(())
    }
}

/// Reconnecting cannot fix these: a refused password must not be sent again,
/// and the rest need the person.
pub(super) fn hopeless(error: &VpnError) -> bool {
    matches!(
        error,
        VpnError::HelperNotInstalled
            | VpnError::HelperNeedsApproval
            | VpnError::HelperOutdated
            | VpnError::HelperNotStarting
            | VpnError::HelperElsewhere(_)
            | VpnError::HelperRegistrationStuck
            | VpnError::Login(
                CampusVpnError::NeedsAccount
                    | CampusVpnError::Rejected
                    | CampusVpnError::NeedsWeb
                    | CampusVpnError::Denied
                    | CampusVpnError::Changed(_)
                    | CampusVpnError::SignIn
            )
    )
}
