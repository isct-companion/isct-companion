use super::*;
use serde_json::json;
#[test]
fn official_form_choices_are_read_from_each_stored_row() {
    let row = json!({"id":"202602431","code":"CSC.T273","quarters":["3Q","4Q"],
        "instructionLanguage":"en",
        "schedule":[{"kind":"weekly","day":1,"periods":[3,4]},{"kind":"intensive"}]});
    // The study guide's mark for the row's code.
    let mark = Recommendation {
        group: "C".into(),
        mark: Some("recommended".into()),
    };
    let option = |family: &str, label: &str| OfficialFilterOption {
        id: "control".into(),
        value: "on".into(),
        label: label.into(),
        family: family.into(),
    };
    let pass = |family: &str, label: &str| {
        official_control_match(&row, Some(&mark), &option(family, label))
    };
    for (family, label) in [
        ("delivery", "月"),
        ("delivery", "集中講義"),
        ("start", "3限"),
        ("language", "英語"),
        ("level", "200番台"),
        ("quarter", "3~4Q"),
        ("requirement", "C"),
        ("recommended", "推奨"),
    ] {
        assert!(pass(family, label), "{family} {label}");
    }
    for (family, label) in [
        ("delivery", "金"),
        ("start", "1限"),
        ("language", "日本語"),
        ("level", "100番台"),
        ("quarter", "1Q"),
        ("requirement", "A"),
    ] {
        assert!(!pass(family, label), "{family} {label}");
    }
    // A row the guide does not mark meets no requirement or mark choice.
    assert!(!official_control_match(
        &row,
        None,
        &option("recommended", "推奨")
    ));
    assert!(!official_control_match(
        &row,
        None,
        &option("requirement", "C")
    ));
    // A choice whose meaning the rows cannot show keeps them: the public
    // catalog has no 科目区分.
    assert!(pass("other", "何か"));
    assert!(pass("category", "研究関連科目"));
}
