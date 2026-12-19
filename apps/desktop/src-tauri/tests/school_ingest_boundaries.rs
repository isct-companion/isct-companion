use adpt_isct::lms::{aggregate_slots, decode_entities};
use serde_json::json;

#[test]
fn dashboard_grid_cells_aggregate_into_contiguous_meetings() {
    let meetings = aggregate_slots(&[
        (7, 1, 3),
        (7, 1, 4),
        (7, 4, 4),
        (7, 4, 3),
        (7, 2, 1),
        (7, 2, 5),
        (9, 3, 1),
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

#[test]
fn moodle_names_are_unescaped_once() {
    assert_eq!(
        decode_entities("Archaeology &amp; Biological Anthropology C"),
        "Archaeology & Biological Anthropology C"
    );
    assert_eq!(decode_entities("&lt;b&gt; &#39;x&#39; &#x41;"), "<b> 'x' A");
    // Not an entity, and double escaping is undone only one level.
    assert_eq!(decode_entities("R&D & more &amp;amp;"), "R&D & more &amp;");
}
