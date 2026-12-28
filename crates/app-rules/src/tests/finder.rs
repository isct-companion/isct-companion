use super::*;
use crate::text::locale::ContentLanguage;

#[test]
fn finder_query_grammar() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("finder-grammar.json")).unwrap();
    let ctx = FinderContext {
        quarter: 3,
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

/// Choosing a draft sets aside the other classes of its subject chosen in
/// the same year: a class under either of the subject's codes, or under both
/// printed as a pair, once however many quarters it runs; never one chosen
/// in another year, a candidate, or a wellness practical's class, which
/// counts in pairs. The year's plan reads it for every draft at once as a
/// choice reads it for one.
#[test]
fn choosing_a_class_sets_aside_the_others_of_its_subject_chosen_that_year() {
    use crate::schedule::plan_rows::plan_rows;
    use crate::school::subjects::SubjectIndex;
    use std::collections::BTreeMap;
    use subject_plan::{chosen_beside, sets_aside};
    let subjects = SubjectIndex::new(
        Vec::new(),
        ["ENT.A635", "LAC.A635"]
            .map(|code| (code.to_owned(), "a635".to_owned()))
            .to_vec(),
    );
    let lecture = json!({"lecture":2.0,"exercise":0.0,"lab":0.0});
    let practical = json!({"lecture":0.0,"exercise":0.0,"lab":1.0});
    let course =
        |id: &str, code: &str, split: &Value| json!({"id":id,"code":code,"creditSplit":split});
    let plan = |course: &str, term: &str, state: &str| json!({"id":format!("{course}@{term}"),"courseId":course,"termId":term,"state":state});
    let workspace = json!({
        "courses": [
            course("ent", "ENT.A635-01", &lecture),
            course("lac", "LAC.A635-02", &lecture),
            course("pair", "ENT.A635(LAC.A635)-03", &lecture),
            course("later", "ENT.A635-04", &lecture),
            course("w1", "LAW.W121-01", &practical),
            course("w2", "LAW.W121-02", &practical),
        ],
        "planItems": [
            plan("ent", "2026-1Q", "planned"),
            plan("lac", "2026-1Q", "planned"),
            plan("lac", "2026-2Q", "planned"),
            plan("pair", "2026-3Q", "candidate"),
            plan("later", "2027-1Q", "planned"),
            plan("w1", "2026-1Q", "planned"),
            plan("w2", "2026-2Q", "planned"),
        ],
    });
    let rows = plan_rows(&workspace);
    let ids = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
    assert_eq!(
        sets_aside(&workspace, &subjects, &rows, 2026),
        BTreeMap::from([
            ("ent".into(), ids(&["lac"])),
            ("lac".into(), ids(&["ent"])),
            ("pair".into(), ids(&["ent", "lac"])),
        ])
    );
    for draft in &rows.drafts {
        let year = draft.term.year;
        let read = sets_aside(&workspace, &subjects, &rows, year);
        assert_eq!(
            chosen_beside(&workspace, &subjects, draft.course_id, year),
            read.get(draft.course_id).cloned().unwrap_or_default(),
            "{}",
            draft.course_id
        );
    }
}
