use super::*;

#[test]
fn history_months_cover_the_enrolled_academic_years_up_to_today() {
    let today = NaiveDate::from_ymd_opt(2026, 6, 15).unwrap();
    assert_eq!(
        months_to_read(&[2026, 2025, 2026], today),
        [
            (2026, 4),
            (2026, 5),
            (2026, 6),
            (2025, 4),
            (2025, 5),
            (2025, 6),
            (2025, 7),
            (2025, 8),
            (2025, 9),
            (2025, 10),
            (2025, 11),
            (2025, 12),
            (2026, 1),
            (2026, 2),
            (2026, 3),
        ]
    );
    let years: Vec<i32> = (2000..2010).collect();
    assert_eq!(months_to_read(&years, today).len(), 48);
}
