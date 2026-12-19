use super::*;

/// Names round-trip, and the wire spelling is the serde one.
#[test]
fn a_change_is_called_by_one_name() {
    for change in WorkspaceChange::ALL {
        assert_eq!(WorkspaceChange::parse(change.name()), Some(change));
        assert_eq!(serde_json::to_value(change).unwrap(), change.name());
    }
    assert_eq!(WorkspaceChange::parse("lectures"), None);
}

/// A records query reads again on every change that feeds one of its
/// fields (`feeding`): the course projection rewrites more than courses,
/// calendar rows move the current term, and settings feed everything.
#[test]
fn records_read_again_on_every_change_that_feeds_their_fields() {
    let feeding = |fields: &[&str]| -> BTreeSet<WorkspaceChange> {
        feeding(
            &fields
                .iter()
                .map(|field| (*field).to_owned())
                .collect::<Vec<_>>(),
        )
        .into_iter()
        .collect()
    };
    let set = |changes: &[WorkspaceChange]| changes.iter().copied().collect::<BTreeSet<_>>();
    assert_eq!(
        feeding(&["freshness", "pageAvailability"]),
        set(&[Freshness, Settings])
    );
    // The projection rewrites course ids in the rows that point at courses;
    // the exam timetable stays in Core and feeds no record.
    for field in [
        "assignments",
        "courses",
        "currentTerm",
        "materials",
        "memberships",
        "planItems",
        "terms",
    ] {
        let fed = feeding(&[field]);
        assert!(fed.contains(&Courses), "{field}");
        assert!(!fed.contains(&Exams), "{field}");
    }
    assert_eq!(fed_fields(Exams), Some(vec![]));
    assert!(feeding(&["currentTerm"]).contains(&Calendar));
    assert!(!feeding(&["courses"]).contains(&Calendar));
    assert_eq!(feeding(&["lmsCourses"]), set(&[Courses, Settings]));
    // Settings shape every projected field.
    assert_eq!(fed_fields(Settings), None);
    assert!(feeding(&["settings"]).contains(&Settings));
}
