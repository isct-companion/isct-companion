//! One-off reads of an assignment's submission as the LMS has it now, for the
//! submission service and for the limits shown where files are handed in.

use super::hand_in::{current_draft_page, module_of};
use app_infra::http::BoxFuture;
use app_jobs::{
    school::{Credential, Held, Lane},
    sync::{PlanEngine, ReadRefused, ReadRequest},
};
use app_local::store::DataStore;
use app_school::{
    browser::{SchoolBrowserEngine, SubmissionError},
    moodle::submission::{HandInLimits, RemoteSubmission, TransportError},
    session::{auth::SchoolAuthProfile, AccountWait},
};
use std::time::Duration;

/// A read of an assignment's submission, sign-in and content downloads included.
const SUBMISSION_READ_DEADLINE: Duration = Duration::from_secs(5 * 60);
/// The LMS reads a submission over the token REST service only.
const SUBMISSION_TOKEN_PATH: &[Credential] = &[Credential::Token];

/// Runs a one-off Moodle submission read through the plan engine so holds
/// refuse it immediately and equal keys share one request.
pub(crate) async fn read<F>(
    plan: &PlanEngine,
    key: String,
    work: F,
) -> Result<RemoteSubmission, TransportError>
where
    F: FnOnce() -> BoxFuture<'static, Result<RemoteSubmission, TransportError>> + Send + 'static,
{
    let read = plan
        .read_submission(
            ReadRequest {
                key,
                lane: Lane::Moodle,
                account: Some((SchoolAuthProfile::Science, SUBMISSION_TOKEN_PATH)),
                deadline: SUBMISSION_READ_DEADLINE,
            },
            work,
        )
        .await;
    match read {
        Ok(result) => result,
        Err(ReadRefused::Held(Held::Account {
            wait: AccountWait::Person,
            ..
        })) => Err(TransportError::SignInRequired),
        Err(refused) => Err(TransportError::NotSent(refused.to_string())),
    }
}

/// Reads the assignment's live file limits for its current draft page through
/// the plan engine so holds refuse it immediately.
pub(crate) async fn limits(
    browser: &SchoolBrowserEngine,
    store: &DataStore,
    plan: &PlanEngine,
    assignment: &str,
) -> Result<HandInLimits, SubmissionError> {
    let page = current_draft_page(store, assignment)?;
    let module = module_of(store, &page)?;
    let key = format!(
        "hand-in-limits:{}:{}",
        module.cmid,
        module.course.unwrap_or(0)
    );
    let browser = browser.clone();
    let remote = read(plan, key, move || {
        Box::pin(async move { browser.remote_submission(module).await })
    })
    .await
    .map_err(SubmissionError::Upload)?;
    Ok(HandInLimits::from(&remote.rules))
}
