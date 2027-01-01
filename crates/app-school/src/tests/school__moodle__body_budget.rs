use super::*;

/// One body is cut short and a whole course read stops taking bodies, so
/// later ones keep their cached copy.
#[test]
fn body_budget_bounds_each_body_and_the_whole_course_read() {
    let budget = BodyBudget::new();
    let long = "あ".repeat(150_000);
    assert!(budget.take(&long).unwrap().chars().count() < 150_000);
    assert!((0..100).any(|_| budget.take(&long).is_none()));
}
