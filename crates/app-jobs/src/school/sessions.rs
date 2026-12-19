//! What the school executors read with, the credential facts the planner holds
//! keys by, and the ending of a read whose session, request or commit did not
//! go through.
use super::{holds::Credentials, reads::KeyEnd};
use crate::engine::{BackgroundWork, Duty};
use app_infra::http::BoxFuture;
use app_local::ingest::lms::IngestError;
use app_rules::freshness::failure::ReadFailure;
use app_school::hosts::NetError;
use app_school::kyomu;
use app_school::moodle::MoodleClient;
use app_school::session::auth::SchoolAuthProfile;
use app_school::session::AccountWait;
use app_school::session::{RunError, SchoolSessions};
use chrono::{DateTime, Utc};
use std::sync::Arc;

/// What the school executors read with.
#[derive(Clone)]
pub struct SchoolReaders {
    pub sessions: SchoolSessions,
    pub moodle: Arc<MoodleClient>,
    /// The 教務Web session's student menu, read once per site instance.
    pub kyomu_menu: kyomu::MenuCache,
}

/// The credential facts the planner holds keys by, as the school sessions
/// and the LMS token's holder keep them now.
pub(crate) fn credentials(readers: &SchoolReaders) -> Credentials {
    let sessions = &readers.sessions;
    // Read first: a fact that moves while the rest is read moves it too, so
    // nothing read here is newer than the version it is filed under.
    let version = sessions.credential_signal().version();
    Credentials {
        version,
        science: sessions.account_facts(SchoolAuthProfile::Science),
        tokyo_tech: sessions.account_facts(SchoolAuthProfile::TokyoTech),
        token: readers
            .moodle
            .token_fact(sessions.account_generation(SchoolAuthProfile::Science)),
    }
}

/// A sign-in's pause without a verdict ends: the account may sign in again
/// and the reads waiting on it go on.
pub struct SessionPauses(pub SchoolSessions);

impl Duty for SessionPauses {
    fn name(&self) -> &'static str {
        "session-pauses"
    }
    fn work(&self) -> BackgroundWork {
        BackgroundWork::Network
    }
    fn next_due(&self) -> Option<DateTime<Utc>> {
        self.0.next_hold_end()
    }
    fn run(self: Arc<Self>) -> BoxFuture<'static, ()> {
        Box::pin(async move { self.0.lift_holds() })
    }
}

/// Cleanup needs the person's retry; ordinary barriers only cancel this run.
pub(crate) fn denied_read(
    sessions: &SchoolSessions,
    profile: SchoolAuthProfile,
    source: String,
) -> KeyEnd {
    if sessions.sign_out_pending(profile) {
        KeyEnd::Blocked {
            profile,
            wait: AccountWait::Person,
            // Decided now, with nothing awaited since the permit was refused.
            version: sessions.credential_signal().version(),
            source,
        }
    } else {
        KeyEnd::Cancelled { source }
    }
}

pub(super) fn paused_at(until_unix: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(until_unix, 0).unwrap_or_else(app_infra::clock::now)
}

/// The ending of a key whose session step failed.
pub(crate) fn session_end<E>(
    error: RunError<E>,
    profile: SchoolAuthProfile,
    source: String,
    op: impl FnOnce(E) -> KeyEnd,
) -> KeyEnd {
    match error {
        RunError::Op(error) => op(error),
        RunError::Blocked(blocked) => KeyEnd::Blocked {
            profile,
            wait: blocked.wait,
            version: blocked.version,
            source,
        },
        RunError::Offline => KeyEnd::Offline { source },
        RunError::Net(error) => net_end(error, source),
        RunError::Cancelled => KeyEnd::Cancelled { source },
        RunError::Deadline => KeyEnd::failed(
            ReadFailure::Timeout,
            source,
            "the read ran past its deadline",
        ),
    }
}

/// A network ending: a paused host holds every key of the host.
pub(crate) fn net_end(error: NetError, source: String) -> KeyEnd {
    match error {
        NetError::HostPaused { host, until_unix } => KeyEnd::HostPaused {
            host,
            until: paused_at(until_unix),
            source,
        },
        NetError::Cancelled => KeyEnd::Cancelled { source },
        error => KeyEnd::failed((&error).into(), source, &error),
    }
}

/// The ending of a complete read the store did not take.
pub(super) fn ingest_end(error: IngestError, source: String) -> KeyEnd {
    let kind = match error {
        IngestError::InvalidPayload(_) => ReadFailure::Parse,
        IngestError::Storage(_) => ReadFailure::Storage,
        IngestError::NotEnrolled(_) => return KeyEnd::NotEnrolled { source },
    };
    KeyEnd::failed(kind, source, error)
}
