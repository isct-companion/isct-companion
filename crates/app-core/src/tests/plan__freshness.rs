use super::*;

fn now() -> DateTime<Utc> {
    "2026-10-20T03:00:00Z".parse().unwrap()
}

fn page(name: &str) -> Key {
    Key::new(Dataset::KyomuPage, name)
}

fn changed(keys: &[(Key, DateTime<Utc>)]) -> Changes {
    Changes {
        keys: keys.iter().cloned().collect(),
        assignments: HashMap::new(),
    }
}

/// The registered list is confirmed daily on the timetable, every fifteen
/// minutes while it is changing; the GPA and requirements pages daily on
/// the grades page; the finder renews nothing; a change keeps grades and
/// declared on daily reads, and only for three days (`d/wdhsvf`,
/// `d/aa17ta`, `d/p26m6s`).
#[test]
fn each_source_keeps_its_own_threshold_and_busy_values() {
    let registrations = page("registrations");
    assert_eq!(
        open_threshold(&View::Timetable, &registrations, false),
        Some(Duration::days(1))
    );
    assert_eq!(
        open_threshold(&View::Timetable, &registrations, true),
        Some(Duration::minutes(15))
    );
    assert_eq!(
        open_threshold(&View::Grades, &page("gpa"), true),
        Some(Duration::days(1))
    );
    assert_eq!(
        open_threshold(&View::Grades, &page("grades"), false),
        Some(Duration::minutes(15))
    );
    assert_eq!(
        open_threshold(&View::Assignments, &Key::lms_assignments(7), false),
        Some(Duration::hours(1))
    );
    assert_eq!(
        open_threshold(&View::Finder { year: 2026 }, &page("grades"), false),
        None
    );
    assert_eq!(
        ttl(&page("profile"), Term::Current, false),
        Some(Duration::days(30))
    );
    assert_eq!(
        ttl(&page("declared"), Term::Current, false),
        Some(Duration::days(7))
    );
    assert_eq!(
        ttl(&page("declared"), Term::Current, true),
        Some(Duration::days(1))
    );
    // A frozen key is never renewed, busy or not.
    assert_eq!(ttl(&page("grades"), Term::Frozen, true), None);
    let changes = changed(&[(page("grades"), now() - Duration::days(2))]);
    assert!(changes.busy(&page("grades"), now()));
    assert!(!changes.busy(&page("grades"), now() + Duration::days(1)));
}

/// A grades change makes the GPA and requirements pages due at once and
/// again a day later, then never on its account; a course whose assignment
/// rows the deadline list changed is due only on an open page.
#[test]
fn another_keys_change_makes_its_followers_due() {
    let gpa = page("gpa");
    let at = now() - Duration::hours(2);
    let changes = changed(&[(page("grades"), at)]);
    let read = |hours: i64| Some(at + Duration::hours(hours));
    assert_eq!(linked_due(&gpa, read(-1), false, &changes), Some(at));
    assert_eq!(
        linked_due(&gpa, read(1), false, &changes),
        Some(at + LINKED_REREAD)
    );
    assert_eq!(linked_due(&gpa, read(25), false, &changes), None);
    assert_eq!(linked_due(&gpa, None, false, &changes), None);
    assert_eq!(
        linked_due(&page("profile"), read(-1), false, &changes),
        None
    );

    let course = Key::lms_assignments(7);
    let changes = Changes {
        keys: HashMap::new(),
        assignments: HashMap::from([(7, at)]),
    };
    assert_eq!(linked_due(&course, read(-5), true, &changes), Some(at));
    assert_eq!(linked_due(&course, read(-5), false, &changes), None);
    assert_eq!(
        linked_due(&Key::lms_assignments(8), read(-5), true, &changes),
        None
    );
}
