//! When an account signs in again (`d/wkdrtx`): how long a 429 holds, when
//! failures add up to a hold, and which of two holds counts.
use super::*;

fn at(raw: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(raw).unwrap().to_utc()
}

// `Retry-After` is delay seconds or an HTTP date; without one, or with one
// that does not parse, five minutes. Never before now, never past a day.
#[test]
fn a_429_holds_until_its_retry_after_or_five_minutes() {
    let now = at("2026-12-13T09:00:00Z");
    assert_eq!(retry_after(Some("120"), now), at("2026-12-13T09:02:00Z"));
    assert_eq!(
        retry_after(Some("Sun, 13 Dec 2026 09:30:00 GMT"), now),
        at("2026-12-13T09:30:00Z")
    );
    assert_eq!(retry_after(None, now), now + RATE_LIMIT_DEFAULT);
    assert_eq!(retry_after(Some(" "), now), now + RATE_LIMIT_DEFAULT);
    assert_eq!(retry_after(Some("soon"), now), now + RATE_LIMIT_DEFAULT);
    assert_eq!(retry_after(Some("-5"), now), now);
    assert_eq!(
        retry_after(Some("Sun, 13 Dec 2026 08:00:00 GMT"), now),
        now,
        "a date gone by"
    );
    assert_eq!(retry_after(Some("999999999"), now), now + RATE_LIMIT_MAX);
}

// Three sign-ins that submitted credentials and failed within ten minutes
// stop the account's sign-ins for ten; failures further apart do not add up.
#[test]
fn three_failures_within_ten_minutes_stop_sign_ins_for_ten() {
    let start = at("2026-12-13T09:00:00Z");
    let mut failures = Failures::default();
    assert_eq!(failures.record(start), None);
    assert_eq!(failures.record(start + Duration::minutes(9)), None);
    // The first one is now eleven minutes old: only two count.
    assert_eq!(failures.record(start + Duration::minutes(11)), None);
    let third = start + Duration::minutes(12);
    let hold = failures.record(third).unwrap();
    assert_eq!(hold.until, third + FAILURE_HOLD);
    assert!(hold.firm());
    assert!(hold.active(third) && !hold.active(hold.until));

    // A hold nobody goes through is never weakened by one the person may
    // lift, however late that one ends; among equals the later counts.
    let ordinary = Hold {
        until: third + Duration::hours(1),
        problem: SchoolSignInProblem {
            kind: Kind::Network,
            message: String::new(),
        },
    };
    let later = Hold::rate_limited(third + Duration::minutes(30));
    assert_eq!(ordinary.clone().or_stronger(Some(hold.clone())), hold);
    assert_eq!(hold.clone().or_stronger(Some(ordinary)), hold);
    assert_eq!(hold.clone().or_stronger(Some(later.clone())), later);
    assert_eq!(later.clone().or_stronger(Some(hold)), later);
}
