//! The account's one verification: whether the school still takes the
//! identity, asked by one bounded SSO with no password.

use super::state::State;
use crate::session::{auth::SchoolAuthProfile, guard, Inner, Permit, Snapshot, VERIFY_DEADLINE};
use std::sync::Arc;
use tokio::sync::watch;

/// How a verification ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::session) enum Checked {
    /// The school accepted the identity: the verified generation.
    Verified(u64),
    /// The identity is gone (the school sent it to its sign-in page, or there
    /// is none to verify).
    Expired,
    /// No verdict: offline, the network, maintenance, out of time, stopped.
    Unconfirmed,
}

impl Inner {
    /// Makes sure `profile`'s identity is verified: one verified less than
    /// `VERIFIED_FRESH` ago is used as it is; otherwise this joins the running
    /// verification or starts one. A verification is one SSO from a new jar
    /// holding the snapshot, within `VERIFY_DEADLINE` for everything (the
    /// wait for a permit, the redirects, the new cookies); the identity
    /// cookies the school sets on the way are kept, and the snapshot they
    /// make is committed, as a new verified generation, only at the SSO's
    /// successful end. It sends no password.
    pub(in crate::session) async fn verify(
        self: &Arc<Self>,
        profile: SchoolAuthProfile,
    ) -> Checked {
        let mut done = {
            let mut state = guard(&self.account(profile).identity.state);
            if let Some(generation) = state.fresh() {
                return Checked::Verified(generation);
            }
            match state.check.clone() {
                Some(check) => check,
                None => match self.start_check(profile, &mut state) {
                    Ok(check) => check,
                    Err(checked) => return checked,
                },
            }
        };
        let checked = match done.wait_for(Option::is_some).await {
            Ok(checked) => checked.unwrap_or(Checked::Unconfirmed),
            Err(_) => Checked::Unconfirmed,
        };
        checked
    }

    /// `Err` is the answer when there is nothing to ask about, or a barrier
    /// or Core's shutdown admits no verification.
    fn start_check(
        self: &Arc<Self>,
        profile: SchoolAuthProfile,
        state: &mut State,
    ) -> Result<watch::Receiver<Option<Checked>>, Checked> {
        let snapshot = state.known.usable().cloned().ok_or(Checked::Expired)?;
        let permit = self.account(profile).owner.permit();
        let permit = permit.ok_or(Checked::Unconfirmed)?;
        let generation = state.generation;
        let (sender, done) = watch::channel(None);
        let inner = self.clone();
        let started = self.tasks.spawn(async move {
            let checked = inner.checking(profile, snapshot, generation, permit).await;
            let _ = sender.send(Some(checked));
        });
        if !started {
            return Err(Checked::Unconfirmed);
        }
        state.check = Some(done.clone());
        Ok(done)
    }

    /// The verification task: the SSO, then its verdict recorded while the
    /// permit is still held.
    async fn checking(
        self: Arc<Self>,
        profile: SchoolAuthProfile,
        snapshot: Arc<Snapshot>,
        generation: u64,
        permit: Permit,
    ) -> Checked {
        let walked = if self.is_offline() {
            None
        } else {
            let cancel = permit.cancel().clone();
            tokio::select! {
                biased;
                _ = cancel.cancelled() => None,
                walked = tokio::time::timeout(VERIFY_DEADLINE, self.check_sso(profile, &snapshot)) => walked.ok(),
            }
        };
        let account = permit.generation();
        let state = &self.account(profile).identity.state;
        let checked = guard(state).checked(generation, walked);
        log::info!(target: "app_school::session", "identity checked profile={profile:?} {checked:?}");
        if checked != Checked::Unconfirmed {
            self.persist(profile, account).await;
            self.changed();
        }
        drop(permit);
        self.publish();
        checked
    }
}
