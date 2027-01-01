//! The executor of leased 教務Web pages, each one read operation of the
//! 教務Web session; it ends and commits as an LMS key does (`super::lms`).
use super::{
    reads::{CommitTo, KeyEnd, Landed, Unlanded},
    sessions::{denied_read, ingest_end, net_end, session_end, SchoolReaders},
};
use crate::engine::Lease;
use app_infra::http::BoxFuture;
use app_local::{
    ingest::{
        kyomu::{apply_kyomu_in_scope, apply_kyomu_payload, record_kyomu_unavailable},
        lms::IngestError,
    },
    store::{sync_state, Transaction, WorkspaceChangeSource},
};
use app_rules::{
    freshness::{self, failure::ReadFailure, Dataset, Key, RunOutcome},
    school::kyomu::{page_url, registration_scope, KyomuPayload, RegistrationScope, PAGES},
};
use app_school::hosts::NetError;
use app_school::kyomu;
use app_school::session::auth::SchoolAuthProfile;
use app_school::session::{Attempt, Operation, Permit, Site};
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

/// Canonical source of a 教務Web page.
fn page_source(page: &str) -> String {
    page_url(page)
        .and_then(|url| Url::parse(&url).ok())
        .map(|url| freshness::source_of_url(&url))
        .unwrap_or_default()
}

/// Writes what one page showed. Only a `scope` may drop courses; without one
/// the page only adds.
fn store_page(
    transaction: &Transaction<'_>,
    page: &KyomuPayload,
    scope: Option<&RegistrationScope>,
    source: String,
) -> Result<Landed, IngestError> {
    let (outcome, changed) = if page.status == "unavailable" {
        record_kyomu_unavailable(transaction, page)?;
        (RunOutcome::Unavailable, 0)
    } else {
        let changed = match scope {
            Some(scope) => apply_kyomu_in_scope(transaction, page, scope)?,
            None => apply_kyomu_payload(transaction, page)?,
        };
        (RunOutcome::Complete, changed)
    };
    Ok(Landed { outcome, changed, source })
}

/// Reads and commits one leased 教務Web page.
pub(crate) async fn read_kyomu_page(
    readers: &SchoolReaders,
    emit: &(dyn Fn(IngestState, usize, String) + Sync),
    lease: &Lease,
) -> KeyEnd {
    let source = page_source(&lease.key.key);
    let page = PAGES.iter().find(|page| page.kind == lease.key.key);
    let Some(kind) = page.map(|page| page.kind) else {
        return KeyEnd::failed(ReadFailure::Unsupported, source, "not a 教務Web page");
    };
    let Some(permit) = readers.sessions.permit(SchoolAuthProfile::TokyoTech) else {
        return denied_read(&readers.sessions, SchoolAuthProfile::TokyoTech, source);
    };
    let read = PageRead {
        readers,
        emit,
        lease,
        permit: &permit,
        source: &source,
    };

    let fetched = match read.fetch(kind).await {
        Ok(fetched) => fetched,
        Err(end) => return end,
    };
    let beside_read = fetched.beside.is_some();
    let unavailable = fetched.page.status == "unavailable";
    let message = fetched.page.message.clone();
    // Committed while the permit holds: a sign-out or reset waits for it.
    let landed = read.land(fetched).await;
    drop(permit);

    match landed {
        Ok(changed) => {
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
        Err(Unlanded::Stale) => KeyEnd::Stale,
        // A page projection refused rolled back whole; it backs off like
        // any other failed read.
        Err(Unlanded::Failed(error)) => {
            emit(IngestState::Error, 0, error.to_string());
            ingest_end(error, source)
        }
        Err(Unlanded::Stopped(error)) => KeyEnd::failed(ReadFailure::Stopped, source, error),
    }
}

/// What one read of a key fetched, ready to commit.
struct Fetched {
    page: KyomuPayload,
    /// The registered list the declared page was read with.
    beside: Option<KyomuPayload>,
}

/// One leased read of a page, under the account's permit.
struct PageRead<'a> {
    readers: &'a SchoolReaders,
    emit: &'a (dyn Fn(IngestState, usize, String) + Sync),
    lease: &'a Lease,
    permit: &'a Permit,
    source: &'a str,
}

impl PageRead<'_> {
    /// The declared page is read with the registered list beside it, in one
    /// operation: only the scope that list has now may drop declared courses
    /// (`d/h8nbng`); a list that proves no scope lets the page only add. The
    /// list commits with the page as the registrations key's own read
    /// (`keys::read_beside`). Either request failing ends the whole key,
    /// as one read, for the planner to hold or back off like any other.
    async fn fetch(&self, kind: &'static str) -> Result<Fetched, KeyEnd> {
        let mut beside = None;
        if kind == "declared" {
            beside = Some(self.page("registrations").await?);
            // Between the two pages: a read that needs the lane more goes first.
            self.lease.checkpoint().await;
            if self.lease.is_cancelled() {
                return Err(self.cancelled());
            }
        }
        let page = self.page(kind).await?;
        Ok(Fetched { page, beside })
    }

    async fn page(&self, kind: &'static str) -> Result<KyomuPayload, KeyEnd> {
        let mut page = KyomuPage {
            kind,
            menu: &self.readers.kyomu_menu,
        };
        let read = self
            .readers
            .sessions
            .run(Site::Kyomu, self.permit, self.lease.deadline(), &mut page)
            .await;
        match read {
            Ok(_) if self.lease.is_cancelled() || self.permit.is_cancelled() => {
                Err(self.cancelled())
            }
            Ok(payload) => Ok(payload),
            Err(error) => {
                let source = || self.source.to_string();
                Err(session_end(error, SchoolAuthProfile::TokyoTech, source(), |error| {
                    if !matches!(error, NetError::HostPaused { .. } | NetError::Cancelled) {
                        (self.emit)(IngestState::Error, 0, error.to_string());
                    }
                    net_end(error, source())
                }))
            }
        }
    }

    fn cancelled(&self) -> KeyEnd {
        KeyEnd::Cancelled { source: self.source.to_string() }
    }

    /// Commits the page and the list read beside it in one transaction.
    async fn land(&self, fetched: Fetched) -> Result<usize, Unlanded<IngestError>> {
        let source = self.source.to_string();
        let target = CommitTo::Workspace(Some(WorkspaceChangeSource::SchoolPull));
        let landed = self.lease.land(target, move |transaction, run| {
            let scope = fetched.beside.as_ref().and_then(registration_scope);
            if let Some(registered) = &fetched.beside {
                let source = page_source("registrations");
                let landed = store_page(transaction, registered, scope.as_ref(), source)?;
                let registrations = Key::new(Dataset::KyomuPage, "registrations");
                sync_state::record_run(transaction, &run.row(&registrations, &landed))?;
            }
            store_page(transaction, &fetched.page, scope.as_ref(), source)
        });
        landed.await
    }
}

#[cfg(all(test, kyomu_captures))]
#[path = "../tests/jobs__school__kyomu.rs"]
mod tests;
