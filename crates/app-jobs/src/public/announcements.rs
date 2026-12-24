//! The executor of the leased announcements key: which file is asked for,
//! and what of its answer is stored (`app_local::store::announcements`).
use crate::engine::Lease;
use crate::school::{Gated, KeyEnd};
use app_local::store::announcements::{has_stored_file, store};
use app_local::store::sync_state::{self, Commit, RunRecord};
use app_local::store::{DataError, WorkspaceChangeSource};
use app_rules::announcements::feed::{parse, Announcement, Format};
use app_rules::freshness::failure::ReadFailure;
use app_rules::freshness::{Outcome, RunOutcome};
use app_school::hosts::NetError;

/// The apps' run-time API, which serves the announcements and the iOS
/// version (`super::updates`). Builds up to
/// 1.4.2 read format 1 from GitHub's raw copy in Isct-Data instead, which ops
/// keeps writing while they are in use.
#[cfg(test)]
use app_infra::http::API_HOST as HOST;
/// The file: a few KB, and a conditional GET answers 304 when it is
/// unchanged.
pub(crate) const URL: &str = "https://api.isctcomp.app/announcements/v2.json";
/// The format 1 file, read only while format 2 is not published (404).
pub(crate) const LEGACY_URL: &str = "https://api.isctcomp.app/announcements/v1.json";
/// The longest file Core accepts.
const LIMIT: usize = 256 * 1024;

enum Fetched {
    /// 304: the stored file is current.
    Unchanged,
    /// 404: the file is not published.
    Missing,
    File {
        etag: Option<String>,
        body: String,
    },
}

/// The raw host answers the file itself; a redirect is no answer Core
/// follows, and shows as `http-3xx`.
async fn fetch(url: &str, etag: Option<&str>) -> Result<Fetched, NetError> {
    let client = app_infra::http::client_builder()
        .timeout(std::time::Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(app_infra::http::classify)?;
    let mut request = client
        .get(url)
        .header(reqwest::header::ACCEPT, "application/json");
    if let Some(etag) = etag {
        request = request.header(reqwest::header::IF_NONE_MATCH, etag);
    }
    let response = request.send().await.map_err(app_infra::http::classify)?;
    let status = response.status();
    if status == reqwest::StatusCode::NOT_MODIFIED {
        return Ok(Fetched::Unchanged);
    }
    if status == reqwest::StatusCode::NOT_FOUND {
        return Ok(Fetched::Missing);
    }
    if !status.is_success() {
        // `http-429` in the run's row is how a rate limit shows.
        return Err(NetError::Http(status.as_u16()));
    }
    let etag = response
        .headers()
        .get(reqwest::header::ETAG)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let bytes = app_infra::http::read_response_limited(response, LIMIT).await?;
    let body = String::from_utf8(bytes).map_err(|error| NetError::Invalid(error.to_string()))?;
    Ok(Fetched::File { etag, body })
}

/// The stored validator names the file it came from (`2 "etag"`), so a
/// format 1 ETag is never sent for the format 2 file or the other way round.
fn validator(format: Format, etag: &str) -> String {
    match format {
        Format::Current => format!("2 {etag}"),
        Format::Legacy => format!("1 {etag}"),
    }
}

fn etag_for(validator: Option<&str>, format: Format) -> Option<&str> {
    let prefix = match format {
        Format::Current => "2 ",
        Format::Legacy => "1 ",
    };
    validator.and_then(|validator| validator.strip_prefix(prefix))
}

fn http_end(status: u16, url: &str) -> KeyEnd {
    let error = NetError::Http(status);
    KeyEnd::failed((&error).into(), url, &error)
}

/// How the read of the format 2 file, then of format 1 while 2 is missing,
/// ended: the alerts when a file came, and the validator to keep.
async fn fetch_alerts(
    known: Option<&str>,
) -> Result<(Option<Vec<Announcement>>, Option<String>), KeyEnd> {
    for (format, url) in [(Format::Current, URL), (Format::Legacy, LEGACY_URL)] {
        let etag = etag_for(known, format);
        match fetch(url, etag).await {
            Ok(Fetched::Missing) => continue,
            Ok(Fetched::Unchanged) if etag.is_some() => {
                return Ok((None, known.map(str::to_owned)))
            }
            Ok(Fetched::Unchanged) => return Err(http_end(304, url)),
            Ok(Fetched::File { etag, body }) => {
                return match parse(&body, format) {
                    Ok(alerts) => Ok((Some(alerts), etag.map(|etag| validator(format, &etag)))),
                    Err(reason) => Err(KeyEnd::failed(ReadFailure::Parse, url, reason)),
                };
            }
            Err(error) => return Err(KeyEnd::failed((&error).into(), url, &error)),
        }
    }
    Err(http_end(404, URL))
}

/// Reads the leased announcements key: conditional GETs, then the alerts and
/// their freshness in one transaction.
pub(crate) async fn read(lease: &Lease) -> KeyEnd {
    let writer = lease.writer();
    let store_handle = writer.store().clone();
    let key = lease.key.clone();
    let known = tokio::task::spawn_blocking(move || {
        store_handle.write(None, |transaction| {
            let state = sync_state::get(transaction, &key)?;
            let has_cached_file = has_stored_file(transaction)?;
            let validator = state
                .and_then(|state| state.validator)
                .filter(|_| has_cached_file);
            Ok::<_, DataError>(validator)
        })
    })
    .await;
    let known = match known {
        Ok(Ok(known)) => known,
        Ok(Err(error)) => return KeyEnd::failed(ReadFailure::Storage, URL, error),
        Err(error) => return KeyEnd::failed(ReadFailure::Stopped, URL, error),
    };
    let fetched = fetch_alerts(known.as_deref()).await;
    if lease.is_cancelled() {
        return KeyEnd::Cancelled { source: URL.into() };
    }
    let (announcements, validator) = match fetched {
        Ok(fetched) => fetched,
        Err(end) => return end,
    };
    let now = app_infra::clock::now();
    let (key, run, started) = (lease.key.clone(), lease.run.clone(), lease.started);
    let written = lease
        .commit(move || {
            writer.write(
                Some(WorkspaceChangeSource::ReferencePull),
                |transaction| -> Result<usize, DataError> {
                    let (changed, outcome) = match &announcements {
                        Some(announcements) => {
                            (store(transaction, announcements)?, RunOutcome::Complete)
                        }
                        None => (0, RunOutcome::Unchanged),
                    };
                    sync_state::commit(
                        transaction,
                        &key,
                        Commit {
                            validator: validator.as_deref(),
                            outcome: Outcome::Complete,
                            message: None,
                        },
                        now,
                    )?;
                    sync_state::record_run(
                        transaction,
                        &RunRecord {
                            run: &run,
                            key: &key,
                            started_at: started,
                            finished_at: now,
                            outcome,
                            changed,
                            requests: None,
                            bytes: None,
                            source: URL,
                            error_kind: None,
                        },
                    )?;
                    Ok(changed)
                },
            )
        })
        .await;
    match written {
        Ok(Ok(changed)) => KeyEnd::Done { changed },
        Ok(Err(Gated::Stale)) => KeyEnd::Stale,
        Ok(Err(Gated::Failed(error))) => KeyEnd::failed(ReadFailure::Storage, URL, error),
        Err(error) => KeyEnd::failed(ReadFailure::Stopped, URL, error),
    }
}

#[cfg(test)]
#[path = "../tests/jobs__public__announcements.rs"]
mod tests;
