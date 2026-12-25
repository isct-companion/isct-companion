use super::*;
use app_local::test_support::workspace::{course, created, Fixture};
use std::{fs, path::PathBuf};

#[test]
fn folder_deleted_outside_the_app_is_missing_and_hand_in_falls_back_to_lms() {
    let fixture = Fixture::new("missing");
    let service = Workspaces::new(fixture.0.clone());
    let created = created(&service, "a");
    fs::write(PathBuf::from(&created.path).join("submit/answer.txt"), "x").unwrap();
    let open = HandInView::of(
        service.find(&course(), "a").unwrap(),
        HandInAvailability::PrepareDraft,
    );
    assert_eq!(open.hand_in, HandInAvailability::PrepareDraft);
    // Closed work goes to LMS even while its workspace is still there.
    let closed = HandInView::of(
        service.find(&course(), "a").unwrap(),
        HandInAvailability::OpenLms,
    );
    assert_eq!(closed.hand_in, HandInAvailability::OpenLms);
    assert!(closed.workspace.is_some());

    fs::remove_dir_all(&created.path).unwrap();
    assert!(matches!(
        service.prepare_upload(&created.path, "a"),
        Err(HandInError::Workspace(WorkspaceError::Missing))
    ));
    assert!(matches!(
        service.workspace_path(&created.path),
        Err(WorkspaceError::Missing)
    ));
    assert!(matches!(
        service.set_submission(&created.path, true, ""),
        Err(WorkspaceError::Missing)
    ));
    service.delete(&created.path).unwrap();
    // The shell reads the kind, not an OS message.
    assert_eq!(
        serde_json::to_value(app_school::browser::SubmissionError::WorkspaceMissing).unwrap(),
        serde_json::json!({"kind": "workspaceMissing"})
    );
    let gone = HandInView::of(
        service.find(&course(), "a").unwrap(),
        HandInAvailability::PrepareDraft,
    );
    assert_eq!(gone.hand_in, HandInAvailability::OpenLms);
    assert!(gone.workspace.is_none());
}

#[test]
fn draft_upload_rechecks_the_stored_assignment_before_reading_files() {
    use serde_json::json;

    let fixture = Fixture::new("draft-eligibility");
    let store = app_local::store::DataStore::initialize_dir(fixture.0.join("data"))
        .unwrap()
        .0;
    let service = AssignmentWorkspaces::new(crate::test_support::course_files(&store));
    let folder = created(&service.at().unwrap(), "a");
    fs::write(PathBuf::from(&folder.path).join("submit/answer.txt"), "x").unwrap();

    let page = "https://lms.s.isct.ac.jp/2026/mod/assign/view.php?id=7";
    let save = |accepts: bool, rev: u64| {
        let row = json!({
            "id": "a", "kind": "assignment", "rev": rev, "updatedAt": "2026-01-01T00:00:00Z",
            "updatedBy": "seed", "courseId": "", "title": "", "details": "",
            "source": {"provider": "lms"}, "sourceUrl": page, "dueAt": "2026-01-01T00:00:00Z",
            "acceptsSubmission": accepts
        });
        app_local::test_support::seed(&store, "assignments", &row);
    };
    save(true, 1);
    let (destination, prepared) = service.prepare_draft("a", Some(&folder.path)).unwrap();
    assert_eq!(destination, page);
    assert_eq!(prepared.files[0].1, "answer.txt");

    save(false, 2);
    assert!(matches!(
        service.prepare_draft("a", Some(&folder.path)),
        Err(HandInError::Unavailable)
    ));
}
