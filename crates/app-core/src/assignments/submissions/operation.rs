//! One LMS write: what it is to send, how far it is, and what a read of the
//! LMS proves about it.
use super::preparation::{Preparation, SnapshotFile};
use app_rules::{error::ErrorCode, freshness::Key};
use app_school::moodle::submission::{
    LmsIdentity, LmsModule, RemoteContent, RemoteState, RemoteStatus, RemoteSubmission,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "agent", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub(crate) enum SubmissionAction {
    /// Upload the snapshot and save it.
    Save,
    /// Remove the submission's content.
    Remove,
}

impl SubmissionAction {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Save => "save",
            Self::Remove => "remove",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "agent", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub(crate) enum OperationState {
    /// Recorded; nothing sent.
    Prepared,
    /// Uploading the snapshot into a new draft area; the submission is
    /// untouched.
    Uploading,
    /// The save or removal is being sent.
    Saving,
    /// The LMS answered; reading it back.
    Verifying,
    Succeeded,
    Failed,
    /// Sent, and nothing says yet whether the LMS applied it.
    OutcomeUnknown,
}

impl OperationState {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Prepared => "prepared",
            Self::Uploading => "uploading",
            Self::Saving => "saving",
            Self::Verifying => "verifying",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::OutcomeUnknown => "outcome_unknown",
        }
    }

    pub(crate) fn settled(self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed)
    }
}

/// One write as callers see it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "agent", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub(crate) struct SubmissionOperation {
    pub id: String,
    pub(crate) preparation_id: String,
    pub assignment_id: String,
    pub action: SubmissionAction,
    pub state: OperationState,
    /// Whether the save or removal may have reached the LMS. Once it may
    /// have, nothing local undoes it.
    pub sent: bool,
    pub failure: Option<ErrorCode>,
    /// Unix seconds.
    pub(crate) created_at: i64,
    pub(crate) updated_at: i64,
}

/// One write as the ledger records it, before anything is sent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Operation {
    pub(super) id: String,
    pub(super) preparation_id: String,
    pub(super) assignment_id: String,
    pub(super) key: String,
    pub(super) identity: LmsIdentity,
    pub(super) account_generation: u64,
    pub(super) module: LmsModule,
    pub(super) assign_id: u64,
    pub(super) action: SubmissionAction,
    pub(super) files: Vec<SnapshotFile>,
    pub(super) baseline: RemoteState,
    pub(super) state: OperationState,
    pub(super) sent: bool,
    /// When the save or removal was sent, in Unix seconds.
    pub(super) sent_at: Option<i64>,
    /// Whether the LMS answered the save or removal without an error.
    pub(super) answered: bool,
    pub(super) failure: Option<ErrorCode>,
    /// Diagnostic text for logs.
    pub(super) detail: Option<String>,
    /// What the LMS held once the write was confirmed.
    pub(super) verified: Option<RemoteState>,
    /// The assignment's resource revision the write raised when it sent
    /// (`PlanEngine::bump_resource`).
    pub(super) revision: u64,
    pub(super) created_at: i64,
    pub(super) updated_at: i64,
}

impl Operation {
    pub(super) fn new(preparation: &Preparation, now: i64) -> Self {
        Self {
            id: uuid::Uuid::now_v7().to_string(),
            preparation_id: preparation.id.clone(),
            assignment_id: preparation.assignment_id.clone(),
            key: preparation.key(),
            identity: preparation.identity.clone(),
            account_generation: preparation.account_generation,
            module: preparation.module,
            assign_id: preparation.assign_id,
            action: preparation.action,
            files: preparation.files.clone(),
            baseline: preparation.baseline.clone(),
            state: OperationState::Prepared,
            sent: false,
            sent_at: None,
            answered: false,
            failure: None,
            detail: None,
            verified: None,
            revision: 0,
            created_at: now,
            updated_at: now,
        }
    }

    pub(super) fn public(&self) -> SubmissionOperation {
        SubmissionOperation {
            id: self.id.clone(),
            preparation_id: self.preparation_id.clone(),
            assignment_id: self.assignment_id.clone(),
            action: self.action,
            state: self.state,
            sent: self.sent,
            failure: self.failure,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }

    /// What one read of the LMS proves about this write.
    pub(super) fn verdict(&self, remote: &RemoteSubmission) -> Verdict {
        // Another account or assignment says nothing about this write.
        if remote.identity != self.identity || remote.assign_id != self.assign_id {
            return Verdict::Inconclusive;
        }
        if remote.state == self.baseline {
            // Nothing moved: only a refusal the LMS answered proves it did
            // not apply; a lost or late answer may still land.
            return match (self.answered, self.failure) {
                (true, Some(failure)) => Verdict::NotApplied(failure),
                _ => Verdict::Inconclusive,
            };
        }

        if !self.leaves(&remote.state) {
            // The LMS holds something this write does not leave.
            return Verdict::NotApplied(ErrorCode::SubmissionMismatch);
        }
        if self.action == SubmissionAction::Remove {
            return Verdict::Applied;
        }
        match &remote.content {
            Some(content) if self.sent_exactly(content) => Verdict::Applied,
            Some(_) => Verdict::NotApplied(ErrorCode::SubmissionMismatch),
            // Same names and sizes, content unseen.
            None => Verdict::Inconclusive,
        }
    }

    /// Whether `state` looks as the submission does after this write.
    fn leaves(&self, state: &RemoteState) -> bool {
        if state.attempt != self.baseline.attempt {
            return false;
        }
        match self.action {
            SubmissionAction::Save => {
                state.status == RemoteStatus::Submitted
                    && state.time_modified > self.baseline.time_modified
                    && state.files.len() == self.files.len()
                    && state.files.iter().zip(&self.files).all(|(remote, local)| {
                        remote.name == local.name && remote.bytes == local.bytes
                    })
            }
            SubmissionAction::Remove => {
                matches!(state.status, RemoteStatus::New | RemoteStatus::Reopened)
                    && state.files.is_empty()
            }
        }
    }

    fn sent_exactly(&self, content: &[RemoteContent]) -> bool {
        content.len() == self.files.len()
            && content
                .iter()
                .zip(&self.files)
                .all(|(remote, local)| remote.name == local.name && remote.sha256 == local.sha256)
    }

    /// The assignment's key the write changes, by the ledger's own record.
    pub(super) fn resource(&self) -> Option<(u64, Key)> {
        self.module
            .course
            .map(|course| (course, Key::lms_assignments(course)))
    }
}

/// What one read proves about a write.
pub(super) enum Verdict {
    Applied,
    NotApplied(ErrorCode),
    /// Until a read can tell, the write stays unknown.
    Inconclusive,
}
