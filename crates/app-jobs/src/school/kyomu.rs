//! The executor of leased 教務Web pages, each one read operation of the
//! 教務Web session; it ends and commits as an LMS key does (`super::lms`).
use super::{
    reads::{Gated, KeyEnd},
    sessions::{denied_read, ingest_end, net_end, session_end, SchoolReaders},
};
use crate::engine::Lease;
use app_infra::http::BoxFuture;
use app_local::{
    ingest::{
        kyomu::{apply_kyomu_in_scope, apply_kyomu_payload, record_kyomu_unavailable},
        lms::IngestError,
    },
    store::{
        sync_state::{self, RunRecord},
        WorkspaceChangeSource,
    },
};
use app_rules::{
    freshness::{self, failure::ReadFailure, Dataset, Key, RunOutcome},
    school::kyomu::{page_url, registration_scope, KyomuPayload, PAGES},
};
use app_school::hosts::NetError;
use app_school::kyomu;
use app_school::session::auth::SchoolAuthProfile;
use app_school::session::{Attempt, Operation, Site};
use serde::{Deserialize, Serialize};
use url::Url;

/// How one extractor result ended.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum IngestState {
    Ok,
    Unavailable,
    Error,
}

/// One 教務Web page, as an operation of the 教務Web session.
struct KyomuPage<'a> {
    kind: &'a str,
    menu: &'a kyomu::MenuCache,
}

impl Operation for KyomuPage<'_> {
    type Output = KyomuPayload;
    type Error = NetError;

    fn attempt(&mut self, attempt: Attempt) -> BoxFuture<'_, Result<KyomuPayload, NetError>> {
        Box::pin(async move { kyomu::page(&attempt, self.menu, self.kind).await })
    }
}

/// Reads and commits one leased 教務Web page.
pub(crate) async fn read_kyomu_page(
    readers: &SchoolReaders,
    emit: &(dyn Fn(IngestState, usize, String) + Sync),
    lease: &Lease,
) -> KeyEnd {
    let source = page_url(&lease.key.key)
        .and_then(|url| Url::parse(&url).ok())
        .map(|url| freshness::source_of_url(&url))
        .unwrap_or_default();
    let Some(kind) = PAGES
        .iter()
        .map(|page| page.kind)
        .find(|kind| *kind == lease.key.key)
    else {
        return KeyEnd::failed(ReadFailure::Unsupported, source, "not a 教務Web page");
    };
    let Some(permit) = readers.sessions.permit(SchoolAuthProfile::TokyoTech) else {
        return denied_read(&readers.sessions, SchoolAuthProfile::TokyoTech, source);
    };
    // The declared page is read with the registered list beside it, in one
    // operation: only the scope that list has now may drop declared courses
    // (`d/h8nbng`); a list that proves no scope lets the page only add. The
    // list commits with the page as the registrations key's own read
    // (`keys::read_beside`). Either request failing ends the whole key,
    // as one read, for the planner to hold or back off like any other.
    let read_page = async |page: &'static str| {
        let read = readers
            .sessions
            .run(
                Site::Kyomu,
                &permit,
                lease.deadline(),
                &mut KyomuPage {
                    kind: page,
                    menu: &readers.kyomu_menu,
                },
            )
            .await;
        match read {
            Ok(_) if lease.is_cancelled() || permit.is_cancelled() => Err(KeyEnd::Cancelled {
                source: source.clone(),
            }),
            Ok(payload) => Ok(payload),
            Err(error) => Err(session_end(
                error,
                SchoolAuthProfile::TokyoTech,
                source.clone(),
                |error| {
                    if !matches!(error, NetError::HostPaused { .. } | NetError::Cancelled) {
                        emit(IngestState::Error, 0, error.to_string());
                    }
                    net_end(error, source.clone())
                },
            )),
        }
    };
    let beside = if kind == "declared" {
        match read_page("registrations").await {
            Ok(registered) => Some(registered),
            Err(end) => return end,
        }
    } else {
        None
    };
    // Between the two pages: a read that needs the lane more goes first.
    if beside.is_some() {
        lease.checkpoint().await;
        if lease.is_cancelled() {
            return KeyEnd::Cancelled { source };
        }
    }
    let payload = match read_page(kind).await {
        Ok(payload) => payload,
        Err(end) => return end,
    };
    let unavailable = payload.status == "unavailable";
    let message = payload.message.clone();
    let writer = lease.writer();
    let (key, run, started, record_source) = (
        lease.key.clone(),
        lease.run.clone(),
        lease.started,
        source.clone(),
    );
    let beside_read = beside.is_some();
    let applied = lease
        .commit(move || {
            writer.write(Some(WorkspaceChangeSource::SchoolPull), |transaction| {
                let scope = match &beside {
                    Some(registered) => {
                        let scope = registration_scope(registered);
                        let registered_unavailable = registered.status == "unavailable";
                        let changed = if registered_unavailable {
                            record_kyomu_unavailable(transaction, registered).map(|()| 0)?
                        } else if let Some(scope) = &scope {
                            apply_kyomu_in_scope(transaction, registered, scope)?
                        } else {
                            apply_kyomu_payload(transaction, registered)?
                        };
                        let registrations = Key::new(Dataset::KyomuPage, "registrations");
                        let source = page_url("registrations")
                            .and_then(|url| Url::parse(&url).ok())
                            .map(|url| freshness::source_of_url(&url))
                            .unwrap_or_default();
                        sync_state::record_run(
                            transaction,
                            &RunRecord {
                                run: &run,
                                key: &registrations,
                                started_at: started,
                                finished_at: app_infra::clock::now(),
                                outcome: if registered_unavailable {
                                    RunOutcome::Unavailable
                                } else {
                                    RunOutcome::Complete
                                },
                                changed,
                                requests: None,
                                bytes: None,
                                source: &source,
                                error_kind: None,
                            },
                        )?;
                        scope
                    }
                    None => None,
                };
                let changed = if unavailable {
                    record_kyomu_unavailable(transaction, &payload).map(|()| 0)?
                } else if let Some(scope) = &scope {
                    apply_kyomu_in_scope(transaction, &payload, scope)?
                } else {
                    apply_kyomu_payload(transaction, &payload)?
                };
                sync_state::record_run(
                    transaction,
                    &RunRecord {
                        run: &run,
                        key: &key,
                        started_at: started,
                        finished_at: app_infra::clock::now(),
                        outcome: if unavailable {
                            RunOutcome::Unavailable
                        } else {
                            RunOutcome::Complete
                        },
                        changed,
                        requests: None,
                        bytes: None,
                        source: &record_source,
                        error_kind: None,
                    },
                )?;
                Ok::<_, IngestError>(changed)
            })
        })
        .await;
    drop(permit);
    match applied {
        Ok(Ok(changed)) => {
            if beside_read {
                lease.landed_beside();
            }
            if unavailable {
                emit(IngestState::Unavailable, 0, message);
            } else {
                emit(IngestState::Ok, changed, format!("{changed} rows changed"));
            }
            KeyEnd::Done { changed }
        }
        Ok(Err(Gated::Stale)) => KeyEnd::Stale,
        // A page projection refused rolled back whole; it backs off like
        // any other failed read.
        Ok(Err(Gated::Failed(error))) => {
            emit(IngestState::Error, 0, error.to_string());
            ingest_end(error, source)
        }
        Err(error) => KeyEnd::failed(ReadFailure::Stopped, source, error),
    }
}

#[cfg(all(test, kyomu_captures))]
#[path = "../tests/jobs__school__kyomu.rs"]
mod tests;
