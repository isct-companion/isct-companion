use super::*;
use app_jobs::cloud::{document::DocumentError, CloudSyncError};
use app_local::store::DataError;
use app_rules::error::StudyProfileError;

/// The wire form is the code name, the values copy interpolates, and the
/// diagnostic text.
#[test]
fn failures_serialize_their_stable_code_and_params() {
    // A wrapped error keeps the code and the values of the failure inside it.
    let duplicate = || StudyProfileError::DuplicateAdmissionTerm {
        term: "2026-1Q".into(),
    };
    let term = DataError::from(duplicate());
    assert_eq!(
        serde_json::to_value(CoreFailure::of(&term)).unwrap(),
        serde_json::json!({
            "code": "study-duplicate-term",
            "params": { "term": "2026-1Q" },
            "detail": term.to_string(),
        })
    );
    let expected = CoreFailure::of(&term);
    use crate::read_models::{finder::FinderError, ReadModelError};
    use app_jobs::{
        exports::SchedulerError, public::updates::AppUpdateError, reminders::ReminderError,
    };
    use app_local::backup::BackupError;
    use app_rules::error::RuleError;
    for wrapped in [
        CoreFailure::of(&ReadModelError::Data(duplicate().into())),
        CoreFailure::of(&ReadModelError::Schedule(duplicate().into())),
        CoreFailure::of(&ReadModelError::Finder(FinderError::Schedule(
            RuleError::from(duplicate()),
        ))),
        CoreFailure::of(&SchedulerError::Export(BackupError::Data(
            duplicate().into(),
        ))),
        CoreFailure::of(&SchedulerError::Storage(duplicate().into())),
        CoreFailure::of(&AppUpdateError::Storage(duplicate().into())),
        CoreFailure::of(&ReminderError::Data(duplicate().into())),
    ] {
        assert_eq!(wrapped, expected);
    }
    #[cfg(feature = "agent")]
    {
        use crate::agent::AgentError;
        use app_local::files::workspaces::WorkspaceError;
        assert_eq!(CoreFailure::of(&AgentError::from(term)), expected);
        for code in [
            ErrorCode::NoteTooLarge,
            ErrorCode::WriteDenied,
            ErrorCode::Network,
            ErrorCode::SignInRequired,
        ] {
            let failure = CoreFailure::new(code, "detail");
            assert_eq!(CoreFailure::of(&AgentError::from(failure.clone())), failure);
        }
        assert_eq!(
            AgentError::from(WorkspaceError::Denied("path".into())).code(),
            ErrorCode::WriteDenied
        );
        assert_eq!(
            AgentError::from(WorkspaceError::Missing).code(),
            ErrorCode::WorkspaceFolderMissing
        );
    }
    let plain = app_school::browser::kyomu_guide::GuideError::TooManyCourses;
    assert_eq!(
        serde_json::to_value(CoreFailure::of(&plain)).unwrap(),
        serde_json::json!({
            "code": "guide-too-many-courses",
            "detail": plain.to_string(),
        })
    );
    // So does a shell's own failure on its way through the sync.
    let store = CoreFailure::new(ErrorCode::IcloudSignedOut, "no account");
    let synced = CloudSyncError::from(DocumentError::Failed(store.clone()));
    assert_eq!(CoreFailure::of(&synced), store);
}
