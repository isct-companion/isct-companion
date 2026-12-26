use super::*;

fn at(date: &str) -> DateTime<Utc> {
    date.parse().unwrap()
}

#[test]
fn history_keeps_the_newest_three_then_daily_for_a_week_then_weekly_for_four() {
    // A Friday; weeks run Monday to Sunday.
    let now = at("2026-10-30T12:00:00Z");
    let dates = [
        "2026-10-30T11:50:00Z", // 0: newest three
        "2026-10-30T11:40:00Z", // 1
        "2026-10-30T11:30:00Z", // 2
        "2026-10-30T09:00:00Z", // 3: the 30th and its week are taken
        "2026-10-29T20:00:00Z", // 4: newest of the 29th
        "2026-10-29T08:00:00Z", // 5: the 29th is taken
        "2026-10-24T00:00:00Z", // 6: newest of the 24th, 6.5 days old
        "2026-10-23T12:00:00Z", // 7: newest of the 23rd, exactly a week old
        "2026-10-22T00:00:00Z", // 8: past a week, its week (19th–25th) taken
        "2026-10-14T00:00:00Z", // 9: newest of the week of the 12th
        "2026-10-02T12:00:00Z", // 10: newest of its week, exactly 28 days old
        "2026-10-01T00:00:00Z", // 11: older than four weeks
        "invalid",              // 12: unknown, never dropped
        "2027-01-01T00:00:00Z", // 13: future, never dropped
    ];
    assert_eq!(expired(dates, now), [3, 5, 8, 11]);
}

#[test]
fn a_quiet_workspace_keeps_its_last_three_versions() {
    let now = at("2026-10-30T00:00:00Z");
    let old = [
        "2026-05-04T00:00:00Z",
        "2026-05-03T00:00:00Z",
        "2026-05-02T00:00:00Z",
        "2026-05-01T00:00:00Z",
        "2026-04-30T00:00:00Z",
    ];
    assert_eq!(expired(old, now), [3, 4]);
    // The last writer's clock is behind. Revision order still protects its copy.
    let skewed = [old[4], old[0], old[1], old[2], old[3]];
    assert_eq!(expired(skewed, now), [3, 4]);
    // Equal dates rank by their given order, so the rest still go.
    let same = ["2026-05-01T00:00:00Z"; 6];
    assert_eq!(expired(same, now), [3, 4, 5]);
}

#[test]
fn two_months_of_hourly_uploads_leave_a_short_list() {
    let now = at("2026-10-30T00:00:00Z");
    let dates = (0..24 * 60)
        .map(|hours| (now - Duration::hours(hours)).to_rfc3339())
        .collect::<Vec<_>>();
    let kept = dates.len() - expired(dates.iter().map(String::as_str), now).len();
    // The newest three (the 30th and two on the 29th), the 28th back to the
    // 23rd, and the weeks of the 12th, the 5th and September 28th.
    assert_eq!(kept, 3 + 6 + 3);
}
