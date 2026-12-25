use super::*;

// The phone starts with a selection rather than a workspace: the stored
// assignment decides, whatever the school's page last said; the files are
// measured, not read, and stay as they are.
#[test]
fn a_selection_goes_only_to_an_assignment_that_takes_files_now() {
    let store = crate::test_support::data("isct-hand-in-store");
    let update_availability = |accepts: bool, rev: u64| {
        let row = serde_json::json!({
            "id": "a", "kind": "assignment", "rev": rev, "updatedAt": "2025-01-01T00:00:00Z",
            "updatedBy": "seed", "courseId": "", "title": "", "details": "",
            "source": {"provider": "lms"}, "sourceUrl": "https://lms.s.isct.ac.jp/2025/mod/assign/view.php?id=100",
            "dueAt": "2025-01-01T00:00:00Z", "acceptsSubmission": accepts,
            "lmsCmid": 100, "lmsCourseId": 7
        });
        app_local::test_support::seed(&store, "assignments", &row);
    };
    let source = crate::test_support::folder("isct-hand-in");
    let select = || {
        let page = current_draft_page(&store, "a")?;
        let (module, files) =
            selection(&store, &page, vec![(source.clone(), "report.txt".into())])?;
        Ok::<_, SubmissionError>((page, module, files))
    };
    update_availability(false, 1);
    // This selection does not yet exist: the stale target has to fail before
    // Core even looks at a file.
    assert!(matches!(
        select(),
        Err(SubmissionError::AssignmentUnavailable)
    ));
    std::fs::write(&source, b"my report").unwrap();
    update_availability(true, 2);
    let (page, module, files) = select().unwrap();
    assert_eq!(
        page,
        "https://lms.s.isct.ac.jp/2025/mod/assign/view.php?id=100&action=editsubmission"
    );
    // The limits read lists the assignment's course.
    assert_eq!(
        module,
        LmsModule {
            cmid: 100,
            course: Some(7)
        }
    );
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].name, "report.txt");
    assert_eq!(files[0].bytes, 9);
    assert_eq!(std::fs::read(&source).unwrap(), b"my report");
}
