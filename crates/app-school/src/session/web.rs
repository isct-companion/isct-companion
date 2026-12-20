//! The identity of an account for the school's web views: got ready for a
//! web operation, written into the view through one exit, or why not.

use super::{
    identity::{self, Checked, Ended},
    Inner, SchoolSessionState, SchoolSessions, Snapshot,
};
use crate::session::auth::SchoolAuthProfile;
use app_infra::lock::Guarded;
use app_infra::web_view::{SharedStore, StoreError, WEB_STORE_LIMIT};
use std::sync::{Arc, Weak};

/// The web views of the accounts, as a sign-out stops them.
pub(crate) trait AccountViews: Send + Sync {
    /// All school views share the store, including public sites and popups.
    fn stop(&self);
    /// The published sessions changed, and with them maybe the hold nobody
    /// goes through that a stopped view names (`SchoolSessions::held_firm`).
    fn holds_changed(&self);
}

/// Why a web operation could not get an account's identity into the web
/// view.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WebStop {
    /// No verdict: offline, the network, maintenance, a hold after a
    /// failure, out of time. No password was sent for it.
    Unreachable,
    /// The school refused the saved credentials.
    Rejected,
    /// The school wants the person on its own page.
    NeedsWeb,
    NotConfigured,
    /// The web cookie store failed or is unusable.
    Storage,
    /// A sign-out or reset, or a newer identity, made it stale.
    Stale,
    /// The shell has no web cookie port.
    Unsupported,
}

impl WebStop {
    fn of(ended: &Ended) -> Self {
        match ended {
            Ended::Refused(problem) if problem.kind.needs_web() => Self::NeedsWeb,
            Ended::Refused(_) => Self::Rejected,
            Ended::NotConfigured => Self::NotConfigured,
            // Only a Connect ends so; a web operation's sign-in joins it as
            // the identity it made (`identity::Inner::sign_in`).
            Ended::NotSaved { .. } => Self::Storage,
            Ended::Unavailable(_) | Ended::Offline | Ended::Stopped => Self::Unreachable,
        }
    }
}

/// An identity a web operation got ready.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Prepared {
    /// The verified generation to write.
    pub(crate) identity: u64,
    /// Getting it used the operation's one sign-in with credentials.
    pub(crate) signed_in: bool,
}

/// A write of an identity into the web view, queued.
pub(crate) struct WebWrite(tokio::sync::oneshot::Receiver<Result<(), StoreError>>);

impl WebWrite {
    /// The platform's answer. It comes well within `WEB_STORE_LIMIT` (macOS:
    /// 25 cookies in 254 ms at worst); past it the store failed.
    pub(crate) async fn landed(self) -> Result<(), WebStop> {
        match tokio::time::timeout(WEB_STORE_LIMIT, self.0).await {
            Ok(Ok(Ok(()))) => Ok(()),
            Ok(Ok(Err(StoreError::Stale))) => Err(WebStop::Stale),
            Ok(Ok(Err(StoreError::Unsupported))) => Err(WebStop::Unsupported),
            answer => {
                log::warn!(target: "app_school::session", "web cookies not written: {answer:?}");
                Err(WebStop::Storage)
            }
        }
    }
}

impl SchoolSessions {
    /// The shell's web cookie port. Set once.
    pub fn attach_web(&self, seed: Arc<dyn SharedStore>) -> bool {
        self.0.web.attach(seed)
    }

    /// Whether the shell gave Core its web cookie port.
    pub(crate) fn seeds_web(&self) -> bool {
        self.0.web.attached()
    }

    /// The school browser engine, whose views a sign-out stops.
    pub(crate) fn attach_views(&self, views: Weak<dyn AccountViews>) {
        *self.0.views.guard() = Some(views);
    }

    /// Grows with every clear of the web view's store the platform
    /// confirmed, which a web operation checks did not move.
    pub(crate) fn web_storage(&self) -> u64 {
        self.0.web.storage()
    }

    /// The identity a web operation can write at once: verified less than
    /// `VERIFIED_FRESH` ago, the account usable. `None` when getting one
    /// needs the school.
    pub(crate) fn fresh(&self, profile: SchoolAuthProfile) -> Option<u64> {
        self.0.fresh(profile)
    }

    /// Gets `profile`'s identity ready for a web operation: a fresh one as
    /// it is, an unverified or aging one verified, and only when there is
    /// none (or the school found it invalid) a sign-in with the saved
    /// credentials. A refusal on record always stops it; a hold after a
    /// failure stops it unless `past_pause` (the person's Reload on the
    /// sign-in page).
    pub(crate) async fn prepare_web(
        &self,
        profile: SchoolAuthProfile,
        past_pause: bool,
    ) -> Result<Prepared, WebStop> {
        self.0.prepare_web(profile, past_pause).await
    }

    /// A web operation's one sign-in with the saved credentials: the web
    /// page refused the verified identity `seen`. A newer identity that
    /// appeared meanwhile is used instead.
    pub(crate) async fn sign_in_web(
        &self,
        profile: SchoolAuthProfile,
        seen: u64,
        past_pause: bool,
    ) -> Result<u64, WebStop> {
        self.0
            .sign_in(profile, seen, identity::How::Web { past_pause })
            .await
            .map_err(|ended| WebStop::of(&ended))
    }

    /// The account name of `profile`'s verified identity, got ready as for
    /// a web operation (`prepare_web`, never past a hold). It is read with
    /// the account's commit held, so it is the name of the credentials that
    /// made that identity: a sign-in applies its identity and saves its
    /// credentials under that lock as one commit.
    #[cfg(feature = "campus-printer")]
    pub(crate) async fn verified_account_name(
        &self,
        profile: SchoolAuthProfile,
    ) -> Result<String, WebStop> {
        let inner = &self.0;
        let prepared = inner.prepare_web(profile, false).await?;
        let account = inner.account(profile);
        let _commit = account.commit.lock().await;
        let Some(permit) = account.owner.permit() else {
            return Err(WebStop::Stale);
        };
        if inner.writable(profile, prepared.identity).is_none() {
            return Err(WebStop::Stale);
        }
        let auth = inner.auth.clone();
        let loaded = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            auth.load(profile)
        })
        .await;
        match loaded {
            Ok(Ok(Some(credentials))) => Ok(credentials.username),
            Ok(Ok(None)) => Err(WebStop::NotConfigured),
            Ok(Err(_)) | Err(_) => Err(WebStop::Storage),
        }
    }

    /// The one exit of an identity into the web view: queues the cookies of
    /// `profile`'s verified generation `identity`, while the account is
    /// usable. The queue drops them if, by their turn, the account was signed out or
    /// reset, that generation is no longer the one to write, or `cancel`
    /// (the web operation's) was cancelled: only a write the platform was
    /// already handed still lands.
    pub(crate) fn seed(
        &self,
        profile: SchoolAuthProfile,
        identity: u64,
        cancel: tokio_util::sync::CancellationToken,
    ) -> Result<WebWrite, WebStop> {
        self.0.seed(profile, identity, cancel, Inner::writable)
    }
}

impl Inner {
    /// Whether nothing stands in the way of the account's identity: its
    /// derived state is normal.
    fn usable(&self, profile: SchoolAuthProfile) -> bool {
        !self.account(profile).owner.sign_out_pending()
            && self.profile(profile).state == SchoolSessionState::Normal
    }

    fn fresh(&self, profile: SchoolAuthProfile) -> Option<u64> {
        self.account(profile)
            .identity
            .fresh()
            .filter(|_| self.usable(profile))
    }

    /// The snapshot a web view may be given: `generation` verified, the
    /// account usable.
    fn writable(&self, profile: SchoolAuthProfile, generation: u64) -> Option<Arc<Snapshot>> {
        self.account(profile)
            .identity
            .verified(generation)
            .filter(|_| self.usable(profile))
    }

    async fn prepare_web(
        self: &Arc<Self>,
        profile: SchoolAuthProfile,
        past_pause: bool,
    ) -> Result<Prepared, WebStop> {
        self.restore(profile).await;
        match self.profile(profile).state {
            SchoolSessionState::NotConfigured => return Err(WebStop::NotConfigured),
            SchoolSessionState::Refused => return Err(WebStop::Rejected),
            SchoolSessionState::NeedsWeb => return Err(WebStop::NeedsWeb),
            SchoolSessionState::Unavailable if !past_pause => return Err(WebStop::Unreachable),
            _ => {}
        }
        if let Some(generation) = self.fresh(profile) {
            return Ok(Prepared {
                identity: generation,
                signed_in: false,
            });
        }
        match self.verify(profile).await {
            Checked::Verified(generation) if self.writable(profile, generation).is_some() => {
                return Ok(Prepared {
                    identity: generation,
                    signed_in: false,
                })
            }
            Checked::Verified(_) | Checked::Unconfirmed => return Err(WebStop::Unreachable),
            Checked::Expired => {}
        }
        let seen = self.account(profile).identity.generation();
        let generation = self
            .sign_in(profile, seen, identity::How::Web { past_pause })
            .await
            .map_err(|ended| WebStop::of(&ended))?;
        Ok(Prepared {
            identity: generation,
            signed_in: true,
        })
    }

    /// `snapshot` answers the cookies of generation `identity` while they may
    /// be written: asked now, and again when the write's turn comes.
    pub(super) fn seed(
        self: &Arc<Self>,
        profile: SchoolAuthProfile,
        identity: u64,
        cancel: tokio_util::sync::CancellationToken,
        snapshot: fn(&Self, SchoolAuthProfile, u64) -> Option<Arc<Snapshot>>,
    ) -> Result<WebWrite, WebStop> {
        if !self.web.attached() {
            return Err(WebStop::Unsupported);
        }
        let Some(permit) = self.account(profile).owner.permit() else {
            return Err(WebStop::Stale);
        };
        let account = permit.generation();
        let Some(cookies) = snapshot(self, profile, identity) else {
            return Err(WebStop::Stale);
        };
        if !self.web.usable() {
            return Err(WebStop::Storage);
        }
        let sessions = Arc::downgrade(self);
        let valid = Box::new(move || {
            !cancel.is_cancelled()
                && sessions.upgrade().is_some_and(|sessions| {
                    sessions.account(profile).owner.generation() == account
                        && snapshot(&sessions, profile, identity).is_some()
                })
        });
        Ok(WebWrite(self.web.write(
            &self.tasks,
            cookies.cookies.clone(),
            valid,
        )))
    }
}
