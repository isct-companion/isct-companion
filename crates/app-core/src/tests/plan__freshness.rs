use super::*;

fn now() -> DateTime<Utc> {
    "2026-10-20T03:00:00Z".parse().unwrap()
}

fn page(name: &str) -> Key {
    Key::new(Dataset::KyomuPage, name)
}

fn changed_at(at: DateTime<Utc>) -> KeyState {
    KeyState {
        dataset: Dataset::KyomuPage.name().into(),
        key: "grades".into(),
        fetched_at: Some(at),
        validator: None,
        outcome: None,
        message: None,
        failures: 0,
        next_eligible: None,
        last_error: None,
        last_used: None,
        changed_at: Some(at),
        due_marks: Vec::new(),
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
    let state = changed_at(now() - Duration::days(2));
    assert!(busy(Some(&state), now()));
    assert!(!busy(Some(&state), now() + Duration::days(1)));
    assert!(!busy(None, now()));
}

/// One function says whether a key is current or over (`d/wtgqyz`): a past
/// academic year's catalog and a month that is over are frozen, this year's
/// and the 教務 pages are current, and a course the stored enrolment list
/// dropped is not read at all.
#[test]
fn every_key_is_current_or_over_by_one_rule() {
    let catalog = |key: &str| Key::new(Dataset::CatalogOfficial, key);
    // 2026-10-20 is in academic year 2026 (April to March).
    assert_eq!(
        term(&catalog("2025/LA"), None, false, now()),
        Some(Term::Frozen)
    );
    assert_eq!(
        term(&catalog("2025/LA/en"), None, false, now()),
        Some(Term::Frozen)
    );
    assert_eq!(
        term(&catalog("2026/LA"), None, false, now()),
        Some(Term::Current)
    );
    let march: DateTime<Utc> = "2027-03-10T03:00:00Z".parse().unwrap();
    assert_eq!(
        term(&catalog("2026/LA"), None, false, march),
        Some(Term::Current)
    );
    let history = |month: &str| Key::new(Dataset::LmsHistory, month);
    assert_eq!(
        term(&history("2026-09"), None, false, now()),
        Some(Term::Frozen)
    );
    assert_eq!(
        term(&history("2026-10"), None, false, now()),
        Some(Term::Current)
    );
    assert_eq!(
        term(&page("grades"), None, true, now()),
        Some(Term::Current)
    );
    assert_eq!(term(&Key::lms_assignments(9), None, true, now()), None);
    assert_eq!(
        term(&Key::lms_assignments(9), None, false, now()),
        Some(Term::Current)
    );
}
