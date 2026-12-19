use super::*;
use app_jobs::cloud::{document::DocumentError, CloudSyncError};
use app_local::store::DataError;
use app_rules::error::StudyProfileError;

/// The wire form is the code name, the values copy interpolates, and the
/// diagnostic text.
#[test]
fn failures_serialize_their_stable_code_and_params() {
    // A wrapped error keeps the code and the values of the failure inside it.
    let term = DataError::from(StudyProfileError::DuplicateAdmissionTerm {
        term: "2026-1Q".into(),
    });
    assert_eq!(
        serde_json::to_value(CoreFailure::of(&term)).unwrap(),
        serde_json::json!({
            "code": "study-duplicate-term",
            "params": { "term": "2026-1Q" },
            "detail": term.to_string(),
        })
    );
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
