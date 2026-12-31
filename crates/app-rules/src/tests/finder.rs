use super::*;
use crate::text::locale::ContentLanguage;
use crate::workspace::records::text_or_empty as text;
use serde_json::{json, Value};

#[test]
fn finder_query_grammar() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("finder-grammar.json")).unwrap();
    let ctx = FinderContext {
        departments: SyllabusDepartment::all()
            .iter()
            .map(|d| FinderDepartment::shown(d, ContentLanguage::En))
            .collect(),
        ..Default::default()
    };
    for case in &cases {
        let input = &case["input"];
        let keys: Vec<String> =
            serde_json::from_value(input.get("keys").cloned().unwrap_or(json!([]))).unwrap();
        let factors = factors_of(&keys, &ctx);
        let actual = match text(case, "kind") {
            "condition" => serde_json::to_value(condition(text(input, "word"), &ctx)).unwrap(),
            "factors" => serde_json::to_value(factors).unwrap(),
            "live" => json!(live_text(text(input, "input"), &ctx)),
            other => panic!("unknown trace {other}"),
        };
        assert_eq!(actual, case["expected"], "{input}");
    }
}
