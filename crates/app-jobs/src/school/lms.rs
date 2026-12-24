//! The executor of leased LMS keys. Each key is one read operation of its
//! site session (`SchoolSessions::run`): the session is recovered at
//! most once inside the call, and a read that cannot reach the school ends
//! the key as a wait for what it said lets it go on, never as a failure. A
//! key reads with the transport its credential path and the token's facts
//! name (`via`), the same table the planner holds keys by. A complete key
//! commits its rows, its freshness and its `sync_runs` row in one transaction
//! inside the lease's write gate, while the account's permit holds; any other
//! ending is returned to the engine, which has it recorded.
use super::{
    holds::{usable_path, Credential},
    reads::{Gated, KeyEnd},
    sessions::{denied_read, ingest_end, paused_at, session_end, SchoolReaders},
};
use crate::engine::{Depth, Lease};
use app_infra::http::BoxFuture;
use app_local::ingest::lms::{
    self as lms_ingest, apply_lms_assign, apply_lms_course, apply_lms_deadlines,
    apply_lms_enrolment, apply_lms_history, IngestError,
};
use app_local::store::sync_state::{self, RunRecord};
use app_local::store::WorkspaceChangeSource;
use app_rules::freshness::failure::ReadFailure;
use app_rules::freshness::{Dataset, Key, RunOutcome};
use app_rules::school::lms::{
    LmsAssignStates, LmsCourseContent, LmsDeadlines, LmsEnrolment, LmsHistoryMonth, StoredModule,
};
use app_school::hosts::Host;
use app_school::moodle::{self, KeyError, LmsReader, MoodleClient, TokenFact, Via};
use app_school::session::auth::SchoolAuthProfile;
use app_school::session::{Attempt, Operation, Site};
use std::{collections::HashMap, sync::Arc};

/// The transport an LMS key reads with: the token while its path keeps it
/// and a token is held or may still be got, else the session cookie.
pub(crate) fn via(key: &Key, depth: Depth, token: &TokenFact) -> Via {
    let tries_token = usable_path(key, depth, token).contains(&Credential::Token)
        && !matches!(token, TokenFact::Absent { launchable: false });
    if tries_token {
        Via::Token
    } else {
        Via::Cookie
    }
}

/// One LMS key, as an operation of the LMS session. The reader the worker
/// keeps across keys opens each transport when a key first needs it.
struct LmsKey<'a> {
    moodle: &'a Arc<MoodleClient>,
    reader: &'a mut Option<LmsReader>,
    lease: &'a Lease,
    stored: &'a HashMap<u64, StoredModule>,
}

impl Operation for LmsKey<'_> {
    type Output = LmsRead;
    type Error = KeyError;

    fn attempt(&mut self, attempt: Attempt) -> BoxFuture<'_, Result<LmsRead, KeyError>> {
        Box::pin(async move {
            let open = self
                .reader
                .get_or_insert_with(|| LmsReader::new(self.moodle.clone()));
            let key = &self.lease.key;
            // Decided on each attempt from the token's facts now: a rerun
            // after a recovered session sees what the first attempt found.
            let token = self.moodle.token_fact(attempt.account_generation());
            let via = via(key, self.lease.depth, &token);
            match key.dataset {
                Dataset::LmsEnrolment => open
                    .enrolment(&attempt, via, self.lease.depth == Depth::Full)
                    .await
                    .map(LmsRead::Enrolment),
                Dataset::LmsDeadlines => {
                    open.deadlines(&attempt, via).await.map(LmsRead::Deadlines)
                }
                Dataset::LmsCourse => {
                    let id = lms_course_key(key).ok_or_else(invalid_key)?;
                    open.course(&attempt, via, id, self.stored)
                        .await
                        .map(LmsRead::Course)
                }
                Dataset::LmsAssign => {
                    let id = lms_course_key(key).ok_or_else(invalid_key)?;
                    open.assign(&attempt, via, id).await.map(LmsRead::Assign)
                }
                Dataset::LmsHistory => {
                    let (year, month) = parse_month(&key.key).ok_or_else(invalid_key)?;
                    open.history(&attempt, via, year, month)
                        .await
                        .map(LmsRead::History)
                }
                _ => Err(invalid_key()),
            }
        })
    }
}

fn invalid_key() -> KeyError {
    KeyError::new("key", moodle::MoodleError::Malformed("invalid key"))
}

/// Reads and commits one leased LMS key. `kept` is the transport the worker
/// keeps open across keys: made here when empty, and put back only after a
/// read that left it in order, so one cut off or blocked opens a new one.
pub(crate) async fn read_lms_key(
    readers: &SchoolReaders,
    kept: &mut Option<LmsReader>,
    lease: &Lease,
) -> KeyEnd {
    let mut reader = kept.take();
    let end = read_key(readers, &mut reader, lease).await;
    let in_order = match &end {
        KeyEnd::Done { .. } | KeyEnd::NotEnrolled { .. } => true,
        KeyEnd::Failed { kind, .. } => *kind != ReadFailure::Timeout,
        _ => false,
    };
    if in_order {
        *kept = reader;
    }
    end
}

async fn read_key(
    readers: &SchoolReaders,
    reader: &mut Option<LmsReader>,
    lease: &Lease,
) -> KeyEnd {
    let key = &lease.key;
    let source = moodle::source(key.dataset);
    let Some(permit) = readers.sessions.permit(SchoolAuthProfile::Science) else {
        return denied_read(&readers.sessions, SchoolAuthProfile::Science, source.into());
    };
    let stored = if key.dataset == Dataset::LmsCourse {
        let Some(id) = lms_course_key(key) else {
            return KeyEnd::failed(ReadFailure::InvalidKey, source, "not a course id");
        };
        match lms_stored_modules(lease, id).await {
            Ok(stored) => stored,
            Err(error) => return KeyEnd::failed(ReadFailure::Storage, source, error),
        }
    } else {
        HashMap::new()
    };
    let mut operation = LmsKey {
        moodle: &readers.moodle,
        reader,
        lease,
        stored: &stored,
    };
    let read = readers
        .sessions
        .run(Site::Lms, &permit, lease.deadline(), &mut operation)
        .await;
    match read {
        Ok(_) if lease.is_cancelled() || permit.is_cancelled() => KeyEnd::Cancelled {
            source: source.into(),
        },
        // Committed while the permit holds: a sign-out or reset waits for it.
        Ok(read) => lms_commit(lease, read).await,
        Err(error) => session_end(error, SchoolAuthProfile::Science, source.into(), |error| {
            lms_end(key, &error)
        }),
    }
}

/// What the store holds of a course's modules, so its read fetches only
/// changed details.
async fn lms_stored_modules(
    lease: &Lease,
    course: u64,
) -> Result<HashMap<u64, StoredModule>, String> {
    let store = lease.writer().store().clone();
    tokio::task::spawn_blocking(move || {
        store.write(None, |transaction| {
            lms_ingest::stored_modules(transaction, course)
        })
    })
    .await
    .map_err(|_| "stopped".to_string())?
    .map_err(|error| error.to_string())
}

/// One complete key: its rows, its freshness and its run record in one
/// transaction, inside the write gate.
async fn lms_commit(lease: &Lease, read: LmsRead) -> KeyEnd {
    let source = moodle::source(lease.key.dataset);
    let writer = lease.writer();
    let (key, run, started) = (lease.key.clone(), lease.run.clone(), lease.started);
    let applied = lease
        .commit(move || {
            writer.write(Some(WorkspaceChangeSource::SchoolPull), |transaction| {
                let now = app_infra::clock::now();
                let changed = match &read {
                    LmsRead::Enrolment(read) => apply_lms_enrolment(transaction, read, now),
                    LmsRead::Deadlines(read) => apply_lms_deadlines(transaction, read, now),
                    LmsRead::Course(read) => apply_lms_course(transaction, read, now),
                    LmsRead::Assign(read) => apply_lms_assign(transaction, read, now),
                    LmsRead::History(read) => apply_lms_history(transaction, read, now),
                }?;
                sync_state::record_run(
                    transaction,
                    &RunRecord {
                        run: &run,
                        key: &key,
                        started_at: started,
                        finished_at: now,
                        outcome: RunOutcome::Complete,
                        changed,
                        requests: None,
                        bytes: None,
                        source,
                        error_kind: None,
                    },
                )?;
                Ok::<_, IngestError>(changed)
            })
        })
        .await;
    match applied {
        Ok(Ok(changed)) => KeyEnd::Done { changed },
        Ok(Err(Gated::Stale)) => KeyEnd::Stale,
        // The transaction rolled back: nothing of this key landed.
        Ok(Err(Gated::Failed(error))) => ingest_end(error, source.into()),
        Err(error) => KeyEnd::failed(ReadFailure::Stopped, source, error),
    }
}

/// The ending of an LMS key that could not be read in full.
fn lms_end(key: &Key, error: &KeyError) -> KeyEnd {
    let source = moodle::source(key.dataset).to_string();
    if error.is_cancelled() {
        return KeyEnd::Cancelled { source };
    }
    if let Some(until) = error.paused_until() {
        return KeyEnd::HostPaused {
            host: Host::Moodle.name(),
            until: paused_at(until),
            source,
        };
    }
    KeyEnd::failed(error.kind(), source, error)
}

/// A complete key read, ready to commit.
pub(crate) enum LmsRead {
    Enrolment(LmsEnrolment),
    Deadlines(LmsDeadlines),
    Course(LmsCourseContent),
    Assign(LmsAssignStates),
    History(LmsHistoryMonth),
}

fn lms_course_key(key: &Key) -> Option<u64> {
    key.key.parse().ok().filter(|id| *id > 0)
}

/// `2026-04` → `(2026, 4)`.
fn parse_month(key: &str) -> Option<(i32, u32)> {
    let (year, month) = key.split_once('-')?;
    let month = month
        .parse()
        .ok()
        .filter(|month| (1..=12).contains(month))?;
    Some((year.parse().ok()?, month))
}
