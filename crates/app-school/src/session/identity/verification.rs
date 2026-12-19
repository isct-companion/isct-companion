//! The account's one verification: whether the school still takes the
//! identity, asked by one bounded SSO with no password.

use super::Trust;
use crate::session::{
    auth::SchoolAuthProfile, guard, site::Walked, Inner, Permit, Snapshot, VERIFIED_FRESH,
    VERIFY_DEADLINE,
};
use std::sync::Arc;
use tokio::{sync::watch, time::Instant};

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
        let account = self.account(profile);
        let identity = &account.identity;
        let mut done = {
            let mut state = guard(&identity.state);
            if let Trust::Verified(at) = state.trust {
                if state.snapshot.is_some() && at.elapsed() < VERIFIED_FRESH {
                    return Checked::Verified(state.generation);
                }
            }
            if let Some(check) = &state.check {
                check.clone()
            } else {
                let Some(snapshot) = state
                    .snapshot
                    .clone()
                    .filter(|_| state.trust != Trust::Invalid)
                else {
                    return Checked::Expired;
                };
                let Some(permit) = account.owner.permit() else {
                    return Checked::Unconfirmed;
                };
                let generation = state.generation;
                let (sender, done) = watch::channel(None);
                state.check = Some(done.clone());
                let inner = self.clone();
                let started = self.tasks.spawn(async move {
                    let checked = inner.checking(profile, snapshot, generation, permit).await;
                    let _ = sender.send(Some(checked));
                });
                if !started {
                    state.check = None;
                    return Checked::Unconfirmed;
                }
                done
            }
        };
        let checked = match done.wait_for(Option::is_some).await {
            Ok(checked) => checked.unwrap_or(Checked::Unconfirmed),
            Err(_) => Checked::Unconfirmed,
        };
        checked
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
        let identity = &self.account(profile).identity;
        let checked = {
            let mut state = guard(&identity.state);
            state.check = None;
            if state.generation != generation {
                // A sign-in made a newer identity meanwhile: it decides.
                match state.trust {
                    Trust::Verified(_) if state.snapshot.is_some() => {
                        Checked::Verified(state.generation)
                    }
                    _ => Checked::Unconfirmed,
                }
            } else {
                match walked {
                    Some(Walked::Ready(fresh)) => {
                        state.generation += 1;
                        state.snapshot = Some(Arc::new(fresh));
                        state.trust = Trust::Verified(Instant::now());
                        state.accepted();
                        Checked::Verified(state.generation)
                    }
                    Some(Walked::SignIn) => {
                        state.trust = Trust::Invalid;
                        Checked::Expired
                    }
                    Some(Walked::Failed) | None => Checked::Unconfirmed,
                }
            }
        };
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
