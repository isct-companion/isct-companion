//! Files handed to an assignment's LMS draft area: which assignment takes
//! them now, from the store. The school gateway opens its page and uploads
//! the files into the area it names; nothing here submits.

#[cfg(feature = "agent")]
use app_infra::http::BoxFuture;
#[cfg(feature = "agent")]
use app_jobs::{
    school::{Credential, Held, Lane},
    sync::{PlanEngine, ReadRefused, ReadRequest},
};
use app_local::store::{DataError, DataStore};
use app_rules::{
    schedule::tasks::HandInAvailability,
    views::{
        course_detail::{self, AssignmentDetail},
        query::{self, WorkspaceQuery},
    },
};
use app_school::{
    browser::{
        selected_files, submission_url, DraftUpload, SchoolBrowserEngine, SubmissionError,
        SubmissionMessages,
    },
    moodle::submission::{LmsModule, UploadFile},
};
#[cfg(feature = "agent")]
use app_school::{
    moodle::submission::{HandInLimits, RemoteSubmission, TransportError},
    session::{auth::SchoolAuthProfile, AccountWait},
};
#[cfg(feature = "agent")]
use std::time::Duration;
use std::{path::PathBuf, sync::Arc};

/// A read of an assignment's submission, sign-in and content downloads included.
#[cfg(feature = "agent")]
const SUBMISSION_READ_DEADLINE: Duration = Duration::from_secs(5 * 60);
/// The LMS reads a submission over the token REST service only.
#[cfg(feature = "agent")]
const SUBMISSION_TOKEN_PATH: &[Credential] = &[Credential::Token];

/// Runs a one-off Moodle submission read through the plan engine so holds
/// refuse it immediately and equal keys share one request.
#[cfg(feature = "agent")]
pub(crate) async fn read_submission_through_plan<F>(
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
#[cfg(feature = "agent")]
pub(crate) async fn hand_in_limits(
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
    let remote = read_submission_through_plan(plan, key, move || {
        Box::pin(async move { browser.remote_submission(module).await })
    })
    .await
    .map_err(SubmissionError::Upload)?;
    Ok(HandInLimits::from(&remote.rules))
}

/// Queues the files for the assignment's LMS draft page. No workspace is
/// needed for this selection.
pub fn prepare_assignment_submission(
    browser: &SchoolBrowserEngine,
    store: &DataStore,
    assignment: &str,
    paths: Vec<(PathBuf, String)>,
    messages: SubmissionMessages,
) -> Result<DraftUpload, SubmissionError> {
    let page = current_draft_page(store, assignment)?;
    let (module, files) = selection(store, &page, paths)?;
    browser.prepare_draft_upload(&page, module, files, messages)
}

/// Queues a desktop workspace's files for the draft page `page`, which the
/// workspace service read from the store; answers the page to open.
#[cfg(feature = "desktop-workspaces")]
pub fn prepare_workspace_submission(
    browser: &SchoolBrowserEngine,
    store: &DataStore,
    page: &str,
    paths: Vec<(PathBuf, String)>,
    messages: SubmissionMessages,
) -> Result<String, SubmissionError> {
    let (module, files) = selection(store, page, paths)?;
    let upload = browser.prepare_draft_upload(page, module, files, messages)?;
    Ok(upload.url)
}

/// The LMS module of the draft page `page`.
fn module_of(store: &DataStore, page: &str) -> Result<LmsModule, SubmissionError> {
    let cmid = submission_url(page)?
        .query_pairs()
        .find(|(key, _)| key == "id")
        .and_then(|(_, value)| value.parse::<u64>().ok())
        .ok_or(SubmissionError::AssignmentUnavailable)?;
    // The limits read lists the course's assignments.
    let course = store
        .lms_course_of(cmid)
        .map_err(|error| SubmissionError::Storage(error.to_string()))?
        .ok_or(SubmissionError::AssignmentUnavailable)?;
    Ok(LmsModule {
        cmid,
        course: Some(course),
    })
}

/// The LMS module of the draft page `page` and the chosen files.
fn selection(
    store: &DataStore,
    page: &str,
    paths: Vec<(PathBuf, String)>,
) -> Result<(LmsModule, Vec<UploadFile>), SubmissionError> {
    let module = module_of(store, page)?;
    let files = selected_files(paths)?;
    Ok((module, files))
}

/// Reads the same current detail used for the assignment page and the desktop workspace.
pub(crate) fn assignment_detail_in(
    store: &DataStore,
    assignment: &str,
) -> Result<(Arc<serde_json::Value>, Option<AssignmentDetail>), DataError> {
    let fields = app_rules::workspace::changes::loaded_fields(query::reads_of(&[
        WorkspaceQuery::AssignmentDetail {
            assignment_id: assignment.into(),
        },
    ]));
    let (workspace, _, _) = store.view(&fields)?;
    let detail = course_detail::assignment_detail(
        &workspace,
        assignment,
        app_infra::clock::now().fixed_offset(),
    );
    Ok((workspace, detail))
}

pub(crate) fn draft_page(detail: &AssignmentDetail) -> Option<String> {
    if detail.hand_in_availability == HandInAvailability::PrepareDraft {
        detail.source_url.clone()
    } else {
        None
    }
}

fn current_draft_page(store: &DataStore, assignment: &str) -> Result<String, SubmissionError> {
    let (_, detail) = assignment_detail_in(store, assignment)
        .map_err(|error| SubmissionError::Storage(error.to_string()))?;
    let page = detail
        .as_ref()
        .and_then(draft_page)
        .ok_or(SubmissionError::AssignmentUnavailable)?;
    submission_url(&page).map(|url| url.to_string())
}

#[cfg(test)]
#[path = "../tests/assignments__hand_in.rs"]
mod tests;
