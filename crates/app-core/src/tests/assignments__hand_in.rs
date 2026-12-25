use super::*;
use app_local::ingest::lms::apply_lms_assign;
use app_rules::school::lms::{AssignState, LmsAssignStates};

// The phone starts with a selection rather than a workspace: what the LMS
// last said of the assignment decides, committed as its own read is; the files
// are measured, not read, and stay as they are.
#[test]
fn a_selection_goes_only_to_an_assignment_that_takes_files_now() {
    let store = crate::test_support::data("isct-hand-in-store");
    let row = serde_json::json!({
        "id": "lms-assignment:100", "kind": "assignment", "rev": 1,
        "updatedAt": "2025-01-01T00:00:00Z", "updatedBy": "seed", "courseId": "", "title": "",
        "details": "", "source": {"provider": "lms"},
        "sourceUrl": "https://lms.s.isct.ac.jp/2025/mod/assign/view.php?id=100",
        "dueAt": "2025-01-01T00:00:00Z", "lmsCmid": 100, "lmsCourseId": 7
    });
    store
        .write(None, |transaction| {
            transaction
                .execute(
                    "INSERT INTO assignments (id,value,hash,updated_at,updated_by,rev)
                     VALUES ('lms-assignment:100',?1,'seed','2025-01-01T00:00:00Z','seed',1)",
                    [row.to_string()],
                )
                .map_err(DataError::from)
        })
        .unwrap();
    let lms_says = |accepts: bool, files: Option<bool>| {
        let state = AssignState {
            submission: "open".into(),
            grade: None,
            accepts_submission: Some(accepts),
            takes_files: files,
        };
        let read = LmsAssignStates {
            course_id: 7,
            states: [(100, state)].into(),
        };
        store
            .write(None, |transaction| {
                apply_lms_assign(transaction, &read, app_infra::clock::now())
            })
            .unwrap();
    };
    let source = crate::test_support::folder("isct-hand-in");
    let select = || {
        let page = current_draft_page(&store, "lms-assignment:100")?;
        let (module, files) =
            selection(&store, &page, vec![(source.clone(), "report.txt".into())])?;
        Ok::<_, SubmissionError>((page, module, files))
    };
    lms_says(false, None);
    // This selection does not yet exist: the stale target has to fail before
    // Core even looks at a file.
    assert!(matches!(
        select(),
        Err(SubmissionError::AssignmentUnavailable)
    ));
    std::fs::write(&source, b"my report").unwrap();
    lms_says(true, None);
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

    // Its settings say files are not how it is handed in, and a later read
    // that does not see the settings keeps that.
    for files in [Some(false), None] {
        lms_says(true, files);
        assert!(select().is_err());
    }
    lms_says(true, Some(true));
    assert!(select().is_ok());
}
