use super::*;

// The phone starts with a selection rather than a workspace: the stored
// assignment decides, before any file is opened and whatever the school's
// page last said, and the files stay as they are.
#[test]
fn a_selection_goes_only_to_an_assignment_that_takes_files_now() {
    let store = crate::test_support::data("isct-hand-in-store");
    let update_availability = |accepts: bool| {
        let row = serde_json::json!({
            "id": "a", "sourceUrl": "https://lms.s.isct.ac.jp/2025/mod/assign/view.php?id=100",
            "dueAt": "2025-01-01T00:00:00Z", "acceptsSubmission": accepts
        });
        store
            .write(None, |transaction| {
                transaction
                    .execute(
                        "INSERT INTO assignments (id,value,hash,updated_at,updated_by,rev)
                         VALUES ('a',?1,?2,'2025-01-01T00:00:00Z','seed',1)
                         ON CONFLICT (id) DO UPDATE SET value=excluded.value, hash=excluded.hash, rev=rev+1",
                        rusqlite::params![row.to_string(), accepts.to_string()],
                    )
                    .map_err(DataError::from)?;
                Ok::<_, DataError>(())
            })
            .unwrap();
    };
    let source = crate::test_support::folder("isct-hand-in");
    let select = || selection(&store, "a", vec![(source.clone(), "report.txt".into())]);
    update_availability(false);
    // This selection does not yet exist: the stale target has to fail before
    // Core even tries to open a file.
    assert!(matches!(
        select(),
        Err(SubmissionError::AssignmentUnavailable)
    ));
    std::fs::write(&source, b"my report").unwrap();
    update_availability(true);
    let (page, files) = select().unwrap();
    assert_eq!(
        page,
        "https://lms.s.isct.ac.jp/2025/mod/assign/view.php?id=100&action=editsubmission"
    );
    let expected = SubmissionFile::from_bytes("report.txt".into(), b"my report");
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].name, expected.name);
    assert_eq!(files[0].data, expected.data);
    assert_eq!(std::fs::read(&source).unwrap(), b"my report");
}
