//! Files handed to an assignment's LMS draft area: which assignment takes
//! them now, from the store. The school gateway opens its page and fills the
//! area; nothing here submits.

use app_local::store::{DataError, DataStore};
use app_rules::{
    files::submission::SubmissionFile,
    schedule::tasks::HandInAvailability,
    views::{
        course_detail::{self, AssignmentDetail},
        query::{self, WorkspaceQuery},
    },
};
use app_school::browser::{
    selected_files, submission_url, DraftUpload, SchoolBrowserEngine, SubmissionError,
    SubmissionMessages,
};
use std::{path::PathBuf, sync::Arc};

/// Queues the files for the assignment's LMS draft page. No workspace is
/// needed for this selection.
pub fn prepare_assignment_submission(
    browser: &SchoolBrowserEngine,
    store: &DataStore,
    assignment: &str,
    paths: Vec<(PathBuf, String)>,
    messages: SubmissionMessages,
) -> Result<DraftUpload, SubmissionError> {
    let (page, files) = selection(store, assignment, paths)?;
    browser.prepare_draft_upload(&page, files, messages)
}

/// The assignment's draft page and the files' content. The assignment is
/// read before any file is opened and once more after the last.
fn selection(
    store: &DataStore,
    assignment: &str,
    paths: Vec<(PathBuf, String)>,
) -> Result<(String, Vec<SubmissionFile>), SubmissionError> {
    let page = current_draft_page(store, assignment)?;
    let files = selected_files(paths)?;
    if current_draft_page(store, assignment)? != page {
        return Err(SubmissionError::AssignmentUnavailable);
    }
    Ok((page, files))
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
