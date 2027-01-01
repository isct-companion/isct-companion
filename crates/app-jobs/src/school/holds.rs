//! Why due work waits: the shell's facts, a paused host, an account whose
//! credentials cannot serve a read, or a key the read lands on.
use super::{
    inputs::Inputs,
    keys::{can_run_in_background, missing_prerequisite, profile_of, Lane},
};
use crate::engine::{Depth, Presence, Priority};
use app_rules::freshness::{Dataset, Key};
use app_school::moodle::TokenFact;
use app_school::session::auth::SchoolAuthProfile;
use app_school::session::{AccountFacts, SignInAdmission, Site};
use app_school::session::{AccountWait, Network};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Why due work is waiting.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "SyncHeld"))]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Held {
    Offline,
    /// Background work waits for Wi-Fi; Interactive still runs.
    Cellular,
    PowerSaver,
    /// The shell suspended the app.
    Background,
    Backoff {
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        until: DateTime<Utc>,
    },
    HostPaused {
        host: String,
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        until: DateTime<Utc>,
    },
    /// No credential on the key's path can serve it and none can be got
    /// now (`hold`): it waits for what the account's admission or
    /// sign-in says lets it go on. Keys whose path still has a usable token
    /// or session go on. Not a failure: no backoff.
    Account {
        profile: SchoolAuthProfile,
        wait: AccountWait,
    },
    Resetting,
    /// Reads once the data it lands on is stored (`keys::prerequisite`):
    /// a course after the enrolment list, its assignments after the course.
    /// Not a failure.
    Prerequisite,
}

/// What the shell has told Core, and what the engine saw of its reads.
#[derive(Clone, Debug)]
pub(crate) struct Facts {
    pub(crate) presence: Presence,
    pub(crate) network: Network,
    pub(crate) power_saver: bool,
    /// Hosts the circuit breaker paused, until when.
    pub(crate) paused: HashMap<&'static str, DateTime<Utc>>,
    /// Keys (at a depth) whose read ended waiting, with the credential
    /// facts' version the sessions decided under: that key is not leased
    /// again until the facts move (`hold`). It never holds another key.
    pub(crate) waited: HashMap<(Key, Depth), Waited>,
}

impl Default for Facts {
    fn default() -> Self {
        Self {
            presence: Presence::default(),
            network: Network::Unknown,
            power_saver: false,
            paused: HashMap::new(),
            waited: HashMap::new(),
        }
    }
}

impl Facts {
    /// Why nothing on `lane` may run now, whoever asks for it.
    fn lane_hold(&self, lane: Lane, now: DateTime<Utc>) -> Option<Held> {
        if self.presence.resetting {
            return Some(Held::Resetting);
        }
        if self.network == Network::Offline {
            return Some(Held::Offline);
        }
        let host = lane.host().name();
        let until = *self.paused.get(host).filter(|until| **until > now)?;
        Some(Held::HostPaused { host: host.into(), until })
    }
}

/// A read that ended waiting (`KeyEnd::Blocked`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Waited {
    /// `Credentials::version` when it ended.
    pub(crate) version: u64,
    pub(crate) held: Held,
}

/// One credential a school read can use.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Credential {
    /// The LMS mobile token: requests carry it alone, no site session.
    Token,
    /// A site session's instance (its cookie jar).
    Site(Site),
}

/// The credential facts of both accounts and the LMS token, read from the
/// school sessions (their owner) when the planner needs them; the planner
/// keeps none of them.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Credentials {
    /// `CredentialSignal::version` when they were read.
    pub(crate) version: u64,
    pub(crate) science: AccountFacts,
    pub(crate) tokyo_tech: AccountFacts,
    /// The LMS token of the Science account's current generation.
    pub(crate) token: TokenFact,
}

impl Default for Credentials {
    /// No school sessions: no account is admitted.
    fn default() -> Self {
        Self {
            version: 0,
            science: AccountFacts::default(),
            tokyo_tech: AccountFacts::default(),
            token: TokenFact::Unchecked,
        }
    }
}

impl Credentials {
    fn account(&self, profile: SchoolAuthProfile) -> &AccountFacts {
        match profile {
            SchoolAuthProfile::Science => &self.science,
            SchoolAuthProfile::TokyoTech => &self.tokyo_tech,
        }
    }

    /// Whether `credential` may serve a read: held, or not yet looked for.
    fn usable(&self, account: &AccountFacts, credential: Credential) -> bool {
        match credential {
            Credential::Token => !matches!(self.token, TokenFact::Absent { .. }),
            Credential::Site(site) => account.sites.contains(&site),
        }
    }

    /// Why a read of `profile`'s account over `path` waits for the account,
    /// derived from the credential facts alone: no admission, or every
    /// credential on the path known unusable while neither the identity's
    /// silent SSO nor a sign-in may get a new one.
    fn account_hold(
        &self,
        profile: SchoolAuthProfile,
        path: &[Credential],
        now: DateTime<Utc>,
    ) -> Option<Held> {
        let account = self.account(profile);
        let wait = |wait: AccountWait| Held::Account { profile, wait };
        if !account.admitted {
            return Some(wait(AccountWait::Person));
        }
        let usable = |credential: &Credential| self.usable(account, *credential);
        if account.identity || path.iter().any(usable) {
            return None;
        }
        match account.sign_in {
            SignInAdmission::Person => Some(wait(AccountWait::Person)),
            SignInAdmission::Paused { until } if until > now => {
                Some(wait(AccountWait::Paused { until }))
            }
            SignInAdmission::Allowed | SignInAdmission::Paused { .. } => None,
        }
    }
}

/// The one table of which credentials a read of `key` at `depth` can use,
/// in the order it tries them; each site session recovers through the
/// identity's SSO, then a sign-in. The executors read with the same table
/// (`lms::via`).
pub(crate) fn credential_path(key: &Key, depth: Depth) -> &'static [Credential] {
    const LMS: Credential = Credential::Site(Site::Lms);
    match key.dataset {
        // Every quarter's grid comes from the signed-in dashboard only.
        Dataset::LmsEnrolment if depth == Depth::Full => &[LMS],
        Dataset::LmsEnrolment
        | Dataset::LmsDeadlines
        | Dataset::LmsCourse
        | Dataset::LmsAssign
        | Dataset::LmsHistory => &[Credential::Token, LMS],
        Dataset::KyomuPage => &[Credential::Site(Site::Kyomu)],
        Dataset::Reference | Dataset::Announcements => &[],
    }
}

/// `credential_path` as the token's facts leave it: without the token when
/// it was found unable to serve one of the key's functions.
pub(crate) fn usable_path(key: &Key, depth: Depth, token: &TokenFact) -> Vec<Credential> {
    let unserved = match token {
        TokenFact::Held { unavailable } => app_school::moodle::token_functions(key.dataset)
            .iter()
            .any(|function| unavailable.contains(function)),
        TokenFact::Unchecked | TokenFact::Absent { .. } => false,
    };
    credential_path(key, depth)
        .iter()
        .copied()
        .filter(|credential| !(unserved && *credential == Credential::Token))
        .collect()
}

/// Why a one-off read (`sync::ReadRequest`) on `lane` over `path` may
/// not run now: the rules of [`Holds::hold`] at Interactive priority, with the
/// account's facts for `path` when `credentials` are the sessions'.
#[cfg(any(test, feature = "agent"))]
pub(crate) fn request_hold(
    lane: Lane,
    account: Option<(SchoolAuthProfile, &[Credential])>,
    facts: &Facts,
    credentials: Option<&Credentials>,
    now: DateTime<Utc>,
) -> Option<Held> {
    facts
        .lane_hold(lane, now)
        .or_else(|| {
            let (profile, path) = account?;
            credentials?.account_hold(profile, path, now)
        })
        .or_else(|| facts.presence.suspended.then_some(Held::Background))
}

/// What says whether a due key may be leased, as it stands at `now`. The plan
/// and the engine's lease both ask, the lease with the facts of that moment.
pub(crate) struct Holds<'a> {
    pub(crate) inputs: &'a Inputs,
    pub(crate) facts: &'a Facts,
    pub(crate) credentials: &'a Credentials,
    pub(crate) now: DateTime<Utc>,
}

impl Holds<'_> {
    /// Why a due key may not be leased now, most fundamental reason first.
    pub(crate) fn hold(&self, key: &Key, priority: Priority, depth: Depth) -> Option<Held> {
        let facts = self.facts;
        if let Some(held) = facts.lane_hold(Lane::of(key.dataset), self.now) {
            return Some(held);
        }
        if let Some(held) = self.credential_hold(key, depth) {
            return Some(held);
        }
        let presence = &facts.presence;
        if presence.suspended || (!presence.foreground && !can_run_in_background(key.dataset)) {
            return Some(Held::Background);
        }
        if priority < Priority::Interactive {
            // The campus map and the announcements use cellular too, as their
            // owner asked.
            if facts.network == Network::Cellular
                && !self.inputs.allow_cellular
                && !app_rules::freshness::reference::raised(key)
                && key.dataset != Dataset::Announcements
            {
                return Some(Held::Cellular);
            }
            if facts.power_saver {
                return Some(Held::PowerSaver);
            }
        }
        // Last: every reason above holds the prerequisite as well.
        missing_prerequisite(key, self.inputs).map(|_| Held::Prerequisite)
    }

    /// Why `key` at `depth` waits for its account's credentials, if it does.
    /// The account's admission comes first: without it no token or cookie is
    /// used. Then the key waits only if every credential on its path is known
    /// unusable and neither the identity's silent SSO nor a sign-in may get a
    /// new session; the sign-in's admission says what it waits for. This key
    /// at this depth, if its own read ended waiting under the facts as they
    /// still are, waits again (no re-lease until they move); that record never
    /// holds another key.
    fn credential_hold(&self, key: &Key, depth: Depth) -> Option<Held> {
        let profile = profile_of(key.dataset)?;
        let path = usable_path(key, depth, &self.credentials.token);
        if let Some(held) = self.credentials.account_hold(profile, &path, self.now) {
            return Some(held);
        }
        let waited = self.facts.waited.get(&(key.clone(), depth))?;
        let pause_is_over = matches!(
            waited.held,
            Held::Account { wait: AccountWait::Paused { until }, .. } if until <= self.now
        );
        let still_waits = waited.version == self.credentials.version && !pause_is_over;
        still_waits.then(|| waited.held.clone())
    }
}
