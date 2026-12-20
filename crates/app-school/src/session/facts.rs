//! What sync reads of the sessions: what each account's credentials allow
//! now, and the signal that it changed.

use super::{SchoolSessions, SignInAdmission, Site};
use crate::session::auth::SchoolAuthProfile;
use app_infra::lock::Guarded;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex,
};

/// Moves whenever a credential fact a school read rests on changes: a site
/// instance installed or retired, the identity snapshot made, restored or
/// found invalid, a refusal recorded or cleared, a hold set or over, the
/// account admitted or not, the LMS token got, refused or found unable to
/// serve a function. Sync compares its `version` and is called on every
/// move; unlike `publish`, it never depends on what shells render.
#[derive(Default)]
pub struct CredentialSignal {
    version: AtomicU64,
    listener: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

impl CredentialSignal {
    pub fn version(&self) -> u64 {
        self.version.load(Ordering::SeqCst)
    }

    /// A fact changed. Callers hold none of the sessions' locks.
    pub fn changed(&self) {
        self.version.fetch_add(1, Ordering::SeqCst);
        let listener = self.listener.guard().clone();
        if let Some(listener) = listener {
            listener();
        }
    }

    /// The one listener (the sync runner). Set once.
    pub fn listen(&self, listener: Arc<dyn Fn() + Send + Sync>) {
        *self.listener.guard() = Some(listener);
    }
}

/// What one account's credentials allow now, as sync reads it. Before the
/// account's saved session is read back (`Inner::restore`), its jars and
/// identity count as present: unchecked, never as gone.
#[derive(Clone, Debug, PartialEq)]
pub struct AccountFacts {
    /// Saved credentials, no sign-out pending, no barrier running: the
    /// admission every read of the account passes first
    /// (`Attempt::authorize`, `Owner::permit`).
    pub admitted: bool,
    /// An identity snapshot the school has not found invalid, and no
    /// anomaly hold running: a site's SSO can take a new instance from it
    /// without a password.
    pub identity: bool,
    /// Whether a sign-in on Core's own may start (`identity::SignInAdmission`).
    pub sign_in: SignInAdmission,
    /// The sites holding an instance.
    pub sites: Vec<Site>,
}

impl Default for AccountFacts {
    /// No sessions at all: nothing is admitted.
    fn default() -> Self {
        Self {
            admitted: false,
            identity: false,
            sign_in: SignInAdmission::Person,
            sites: Vec::new(),
        }
    }
}

impl SchoolSessions {
    /// The signal sync listens to, shared with the LMS token's holder.
    pub fn credential_signal(&self) -> Arc<CredentialSignal> {
        self.0.credentials.clone()
    }

    /// What `profile`'s credentials allow now. Reads only memory.
    pub fn account_facts(&self, profile: SchoolAuthProfile) -> AccountFacts {
        let account = self.0.account(profile);
        let restored = account.restored.initialized();
        let (identity, sign_in) = self.0.identity_facts(profile);
        AccountFacts {
            admitted: account.owner.admits() && account.identity.configured(),
            identity: identity || !restored,
            sign_in,
            sites: account
                .sites
                .iter()
                .filter(|site| !restored || site.present())
                .map(|site| site.site)
                .collect(),
        }
    }
}
