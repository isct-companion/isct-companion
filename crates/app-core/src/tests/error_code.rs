use super::*;

/// Shells show `error.<code>` from the shared catalogs and nothing else, so
/// every code needs copy in every language, and no copy may outlive its code.
#[test]
fn every_code_has_copy_in_every_locale() {
    let catalogs = [
        ("en", include_str!("../../../../resources/locales/en.json")),
        ("ja", include_str!("../../../../resources/locales/ja.json")),
        ("zh", include_str!("../../../../resources/locales/zh.json")),
    ];
    for (language, raw) in catalogs {
        let catalog: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(raw).unwrap();
        for code in ErrorCode::ALL {
            let key = format!("error.{}", code.name());
            assert!(
                catalog
                    .get(&key)
                    .and_then(|copy| copy.as_str())
                    .is_some_and(|copy| !copy.is_empty()),
                "{language} has no copy for {key}"
            );
        }
        for key in catalog.keys().filter(|key| key.starts_with("error.")) {
            assert!(
                ErrorCode::ALL
                    .iter()
                    .any(|code| key == &format!("error.{}", code.name())),
                "{language} keeps copy for a code Core no longer raises: {key}"
            );
        }
    }
}

/// The wire form is the code name, the values copy interpolates, and the
/// diagnostic text; serde and `name` must agree, or shells look up the
/// wrong key.
#[test]
fn failures_serialize_their_stable_code_and_params() {
    for code in ErrorCode::ALL {
        assert_eq!(serde_json::to_value(code).unwrap(), code.name());
    }
    // A wrapped error keeps the code and the values of the failure inside it.
    let failure = CoreFailure::of(&DataError::from(
        StudyProfileError::DuplicateAdmissionTerm {
            term: "2026-1Q".into(),
        },
    ));
    assert_eq!(
        serde_json::to_value(&failure).unwrap(),
        serde_json::json!({
            "code": "study-duplicate-term",
            "params": { "term": "2026-1Q" },
            "detail": "study stages cannot share admission term 2026-1Q",
        })
    );
    let plain = CoreFailure::of(&crate::kyomu_guide::GuideError::TooManyCourses);
    assert_eq!(
        serde_json::to_value(&plain).unwrap(),
        serde_json::json!({
            "code": "guide-too-many-courses",
            "detail": "Too many courses for the registration guide.",
        })
    );
    // So does a shell's own failure on its way through the sync.
    let store = CoreFailure::new(ErrorCode::IcloudSignedOut, "no account");
    let synced = CloudSyncError::from(DocumentError::Failed(store.clone()));
    assert_eq!(CoreFailure::of(&synced), store);
}
