use super::*;

fn now() -> DateTime<Utc> {
    "2026-10-20T03:00:00Z".parse().unwrap()
}

/// One function says whether a key is current or over (`d/wtgqyz`): a month
/// that is over is frozen, this month and the 教務 pages are current, and a
/// course the stored enrolment list dropped is not read at all.
#[test]
fn every_key_is_current_or_over_by_one_rule() {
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
        term(&Key::new(Dataset::KyomuPage, "grades"), None, true, now()),
        Some(Term::Current)
    );
    assert_eq!(term(&Key::lms_assignments(9), None, true, now()), None);
    assert_eq!(
        term(&Key::lms_assignments(9), None, false, now()),
        Some(Term::Current)
    );
}
