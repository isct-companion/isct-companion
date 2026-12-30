use super::*;

#[test]
fn dashboard_grid_cells_aggregate_into_contiguous_meetings() {
    let slot = |course, day, period| Slot { course, day, period };
    let meetings = aggregate_slots(&[
        slot(7, 1, 3),
        slot(7, 1, 4),
        slot(7, 4, 4),
        slot(7, 4, 3),
        slot(7, 2, 1),
        slot(7, 2, 5),
        slot(9, 3, 1),
    ]);
    assert_eq!(
        meetings[&7],
        vec![
            json!({"day": 1, "periods": [3, 4]}),
            json!({"day": 2, "periods": [1, 1]}),
            json!({"day": 2, "periods": [5, 5]}),
            json!({"day": 4, "periods": [3, 4]}),
        ]
    );
    assert_eq!(meetings[&9], vec![json!({"day": 3, "periods": [1, 1]})]);
}
