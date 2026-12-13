//! The rules that stop an account's sign-ins (d/wkdrtx): how long a 429
//! holds, and when failures after the credentials went out add up.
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

// Three failures after the credentials went out within ten minutes stop
// sign-ins for ten minutes; failures further apart do not add up, and the
// count starts again after a cooldown. One cooldown never shortens another.
#[test]
fn three_failures_within_ten_minutes_stop_sign_ins_for_ten() {
    let start = at("2026-12-13T09:00:00Z");
    let mut failures = Failures::default();
    assert_eq!(failures.record(start), None);
    assert_eq!(failures.record(start + Duration::minutes(9)), None);
    // The first one is now eleven minutes old: only two count.
    assert_eq!(failures.record(start + Duration::minutes(11)), None);
    let third = start + Duration::minutes(12);
    assert_eq!(
        failures.record(third),
        Some(Cooldown::TooManyAttempts {
            until: third + FAILURE_COOLDOWN
        })
    );
    assert!(failures.is_empty());

    let short = Cooldown::RateLimited {
        until: start + Duration::minutes(1),
    };
    let long = Cooldown::TooManyAttempts {
        until: start + Duration::minutes(30),
    };
    assert_eq!(short.longer(Some(long)), long);
    assert_eq!(long.longer(Some(short)), long);
    assert!(long.active(start) && !long.active(start + Duration::minutes(30)));
}
