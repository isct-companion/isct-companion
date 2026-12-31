use super::*;
use app_local::{
    ingest::subscriptions,
    test_support::{isct_data, offering, science, seed},
};
use app_rules::test_support::typed;
use app_rules::{
    finder::{FinderAction, FinderClash, FinderRowView, Suggestion},
    school::{departments::SyllabusDepartment, subjects::SubjectIndex},
    workspace::{
        contracts::Offering, records::text_or_empty as text, study_profile::CourseEligibilityStatus,
    },
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn stored(offerings: &[Value]) -> Vec<Offering> {
    let stored = |row: &Value| {
        let mut row = row.clone();
        for (field, value) in [
            ("rev", json!(1)),
            ("updatedAt", json!("")),
            ("updatedBy", json!("")),
        ] {
            row[field] = value;
        }
        serde_json::from_value(row).unwrap()
    };
    offerings.iter().map(stored).collect()
}

fn finder(workspace: &Value, offerings: &[Value], request: FinderRequest) -> FinderPage {
    let workspace = typed(workspace);
    finder_page(&workspace, stored(offerings), SubjectIndex::default(), request).unwrap()
}

fn ids(rows: &[FinderRowView]) -> Vec<&str> {
    rows.iter().map(|row| text(&row.course, "id")).collect()
}

#[test]
#[ignore = "needs Isct-Data in ISCT_DATA_DIR"]
fn isct_data_first_year_eligibility_uses_the_planned_year_and_keeps_all_course_search_visible() {
    let liberal = isct_data("courses/2026/undergraduate-7.json");
    let offerings = [
        science("202623928"),
        science("202602427"),
        offering(&liberal, "202600900"),
        offering(&liberal, "202600691"),
        science("202602444"),
    ];
    let workspace = json!({
        "currentTerm":"2026-3Q",
        "academicProfile":{"admissionYear":2026,"studyEnrollments":[{
            "stage":"undergraduate","entryKind":"regular","entryGrade":1,
            "admittedTerm":"2026-1Q"
        }]},
        "settings":{},
        "courses":[], "memberships":[], "planItems":[]
    });
    let request = |term: &str,
                   keys: Vec<&str>,
                   include_ineligible: bool,
                   action: Option<FinderAction>| FinderRequest {
        year: term[..4].parse().unwrap(),
        term: term.into(),
        include_ineligible,
        keys: keys.into_iter().map(str::to_string).collect(),
        input: String::new(),
        action,
        offset: 0,
        limit: 100,
    };

    let default = finder(&workspace, &offerings, request("2026-3Q", vec![], false, None));
    assert_eq!((default.stored, default.ineligible), (5, 4));
    assert_eq!(ids(&default.rows), vec!["202623928"]);
    assert!(default.rows[0].eligibility.is_none());
    let all = finder(&workspace, &offerings, request("2026-3Q", vec![], true, None));
    assert_eq!(all.total, 5, "explicit all-course search stays visible");
    let humanities = all
        .rows
        .iter()
        .find(|row| text(&row.course, "id") == "202600900")
        .and_then(|row| row.eligibility.clone())
        .unwrap();
    assert_eq!(
        humanities.reason,
        app_rules::workspace::study_profile::CourseEligibilityReason::UndergraduateFirstYearUpperLevel
    );
    // Rows come a page at a time; the count is of every match.
    let second = finder(
        &workspace,
        &offerings,
        FinderRequest {
            offset: 3,
            limit: 1,
            ..request("2026-3Q", vec![], true, None)
        },
    );
    assert_eq!((second.total, second.offset), (5, 3));
    assert_eq!(ids(&second.rows), [text(&all.rows[3].course, "id")]);

    let pasted = finder(
        &workspace,
        &offerings,
        request(
            "2026-3Q",
            vec![],
            false,
            Some(FinderAction::Paste {
                text: "XCO.B102 CSC.T262 LAH.T202 LAW.W221 CSC.T364".into(),
            }),
        ),
    );
    assert_eq!(ids(&pasted.pasted), vec!["202623928"]);
    assert_eq!(pasted.ineligible_codes, vec!["CSC.T262", "LAH.T202", "LAW.W221", "CSC.T364"]);

    let mut second_year = workspace.clone();
    second_year["academicProfile"]["admissionYear"] = json!(2025);
    second_year["academicProfile"]["studyEnrollments"][0]["admittedTerm"] = json!("2025-1Q");
    let second_year = finder(&second_year, &offerings, request("2026-3Q", vec![], false, None));
    assert_eq!((second_year.total, second_year.ineligible), (5, 0));

    let mut unknown = workspace;
    unknown["academicProfile"] = json!({});
    let unknown = finder(&unknown, &offerings, request("2026-3Q", vec![], false, None));
    assert_eq!(unknown.ineligible, 0);
    assert!(unknown.rows.iter().all(|row| row
        .eligibility
        .as_ref()
        .is_some_and(|result| result.status == CourseEligibilityStatus::Unknown)));
}

/// A workspace whose timetable holds these published courses as drafts.
fn drafts(term: &str, plans: &[(&str, &str)]) -> Value {
    let plan = |(id, term): &(&str, &str)| {
        json!({
            "id":format!("{term}:{id}"), "kind":"plan-item", "rev":1, "updatedAt":"2026-04-01T00:00:00Z",
            "updatedBy":"test", "termId":term, "courseId":id, "offeringId":id, "state":"planned"
        })
    };
    json!({
        "currentTerm":term, "settings":{}, "memberships":[],
        "courses":plans.iter().map(|(id, term)| planned(id, term)).collect::<Vec<_>>(),
        "planItems":plans.iter().map(plan).collect::<Vec<_>>(),
    })
}

/// What each found row says it would clash with, by course id.
fn clashes(
    workspace: &Value,
    offerings: Vec<Value>,
    keys: &[&str],
) -> BTreeMap<String, Vec<String>> {
    let term = &workspace["currentTerm"];
    finder_page(
        &typed(workspace),
        stored(&offerings),
        SubjectIndex::default(),
        serde_json::from_value(json!({"year":2026,"term":term,"keys":keys})).unwrap(),
    )
    .unwrap()
    .rows
    .iter()
    .map(|row| {
        let named = |clash: &FinderClash| {
            let what = clash.course_id.as_ref().unwrap_or(&clash.title);
            [clash.term_id.as_deref(), Some(what)]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ")
        };
        let id = text(&row.course, "id").to_owned();
        (id, row.clashes.iter().map(named).collect())
    })
    .collect()
}

#[test]
fn a_row_names_what_it_would_clash_with_in_every_quarter_it_joins() {
    // The course itself, one in other periods and an intensive one are none.
    let same_quarter = drafts(
        "2026-3Q",
        &["202602427", "202602425", "202602444", "202602455"].map(|id| (id, "2026-3Q")),
    );
    let rows = clashes(&same_quarter, vec![science("202602427"), science("202602455")], &[]);
    assert_eq!(rows["202602427"], ["202602444"]);
    assert!(rows["202602455"].is_empty());

    // 202602404 runs in 3Q and 4Q, so it counts in both; a 3Q course does
    // not meet what 4Q holds.
    let both = drafts("2026-3Q", &[("202602421", "2026-3Q"), ("202602433", "2026-4Q")]);
    let rows = clashes(&both, vec![science("202602404"), science("202602427")], &[]);
    assert_eq!(rows["202602404"], ["202602421", "2026-4Q 202602433"]);
    assert!(rows["202602427"].is_empty());

    // Added in 3Q, it holds its slot in 4Q too, and a search for free slots
    // leaves out both it and what clashes with it.
    let placed = drafts("2026-4Q", &[("202602404", "2026-3Q"), ("202602404", "2026-4Q")]);
    let offerings = || vec![science("202602404"), science("202602433")];
    assert_eq!(clashes(&placed, offerings(), &[])["202602433"], ["202602404"]);
    assert!(clashes(&placed, offerings(), &["空き"]).is_empty());
}

#[test]
fn clashes_follow_the_clock_the_timetable_draws() {
    let mut workspace = drafts("2026-3Q", &[("202602427", "2026-3Q")]);
    let found = |workspace: &Value, offering: Value| {
        clashes(workspace, vec![offering], &[])
            .into_values()
            .next()
            .unwrap()
    };
    // 202602427 meets on Tuesday 3–4限, 10:45–12:25. A course saved with its
    // own times counts by them.
    let own = |start: &str, end: &str| json!([{"days":[2],"periods":[],"startTime":start,"endTime":end,"room":""}]);
    let mut manual = planned("202602396", "2026-3Q");
    manual["meetings"] = own("10:00", "11:00");
    workspace["courses"] = json!([manual]);
    workspace["planItems"][0]["courseId"] = "202602396".into();
    assert_eq!(found(&workspace, science("202602427")), ["202602396"]);
    workspace["courses"][0]["meetings"] = own("09:00", "10:45");
    assert!(found(&workspace, science("202602427")).is_empty());

    // The person's weekly event is named too, and leaves the slot free.
    workspace["events"] = json!([{"id":"work","kind":"event","rev":1,"updatedAt":"2026-04-01T00:00:00Z",
        "updatedBy":"test","termId":"2026-3Q","title":"Work","room":"","days":[2],
        "startTime":"12:00","endTime":"13:00"}]);
    assert_eq!(found(&workspace, science("202602427")), ["Work"]);
    assert_eq!(clashes(&workspace, vec![science("202602427")], &["空き"]).len(), 1);

    // 演習 and 実験 of one class meet in turns, so they never clash.
    let half = |code: &str| {
        let mut row = science("202602396");
        row["code"] = code.into();
        row["id"] = code.into();
        row
    };
    let mut turns = drafts("2026-3Q", &[("202602396", "2026-3Q")]);
    turns["courses"][0]["code"] = "LAS.P105-01".into();
    assert!(found(&turns, half("LAS.P107-01")).is_empty());
    assert_eq!(found(&turns, half("LAS.P106-01")), ["202602396"]);
}

/// A planned course as the store holds it, with the fields a write adds.
fn planned(id: &str, term: &str) -> Value {
    let course = app_rules::merge::catalog::planned_catalog_course(
        &stored(&[science(id)])[0],
        id,
        term,
        ContentLanguage::En,
        &app_rules::workspace::periods::default_teaching_periods(),
    )
    .unwrap();
    let mut course = json!(course);
    course["rev"] = 1.into();
    course["updatedAt"] = "2026-04-01T00:00:00Z".into();
    course["updatedBy"] = "test".into();
    course
}

#[test]
fn teacher_room_and_overlap_filters_run_on_the_stored_catalog() {
    let file: subscriptions::CourseFile = serde_json::from_str(include_str!(
        "../../tests/fixtures/subscriptions/data/2026/courses.json"
    ))
    .unwrap();
    let courses: Vec<Value> = file
        .offerings
        .iter()
        .map(|o| o.row(2026, &file.group.id))
        .collect();
    let search = |keys: Vec<&str>| {
        let request = serde_json::from_value(
            json!({"year":2026,"term":"2026-3Q","includeIneligible":true,"keys":keys}),
        )
        .unwrap();
        finder_page(
            &typed(&json!({"currentTerm":"2026-3Q"})),
            stored(&courses),
            SubjectIndex::default(),
            request,
        )
        .unwrap()
        .rows
    };
    let rows = search(vec!["teacher:Gondow", "room:W9", "火3-4"]);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].course["id"], "202602427");
    assert_eq!(rows[0].course["schedule"][0]["room"], "W9-324");
    for key in ["teacher:Ono", "room:M-178", "火5-6"] {
        assert!(!search(vec![key])
            .iter()
            .any(|r| r.course["id"] == "202602427"));
    }
    assert!(search(vec!["火7-8"])
        .iter()
        .any(|r| r.course["id"] == "202602443"));
}

#[test]
#[ignore = "needs Isct-Data in ISCT_DATA_DIR"]
fn isct_data_catalog_filters_work_with_published_course_levels_and_no_department() {
    let workspace = json!({"currentTerm":"2026-3Q","courses":[],"memberships":[],"planItems":[],
        "settings":{}});
    let graduate = offering(&isct_data("courses/2026/graduate-4.json"), "202604013");
    let request = |keys: Value, input: &str| {
        serde_json::from_value(json!({
            "year":2026,"term":"2026-3Q","keys":keys,"input":input
        }))
        .unwrap()
    };
    let courses = [graduate.clone()];
    let view = finder(&workspace, &courses, request(json!(["400番台"]), "level:4"));
    assert!(view.context.recommended.is_empty());
    assert_eq!(view.rows.len(), 1);
    let levels = finder(&workspace, &courses, request(json!([]), "level:4"));
    assert!(levels.live.is_empty());
    assert!(matches!(&levels.suggestions[..],
        [Suggestion::Condition{condition, ..}] if condition.label == "400番台"));
    // A word that also names a department narrows the rows by text while it
    // is typed, and the department is still offered as a condition.
    let physics = offering(&isct_data("courses/2026/undergraduate-1.json"), "202601693");
    let typed = finder(&workspace, &[graduate, physics.clone()], request(json!([]), "物理"));
    assert_eq!(typed.live, "物理");
    assert_eq!(ids(&typed.rows), ["202601693"]);
    assert!(typed.suggestions.iter().any(|s| matches!(
        s,
        Suggestion::Condition { condition, .. }
            if condition.r#type == "dept"
                && condition.key == "physics"
                && condition.label == "Physics"
    )));
    // A key saved under the department's Japanese name still finds it, now
    // under its English id.
    let saved = finder(&workspace, &courses, request(json!(["物理学系"]), ""));
    assert_eq!(saved.factors[0].alts[0].key, "physics");
    // A course named by the typed word is still suggested when it misses a
    // chosen condition, marked as outside it.
    let physics = std::slice::from_ref(&physics);
    let outside = |page: FinderPage| {
        page.suggestions.iter().find_map(|s| match s {
            Suggestion::Course { outside, .. } => Some(*outside),
            _ => None,
        })
    };
    let named = |key: &str| outside(finder(&workspace, physics, request(json!([key]), "物理")));
    assert_eq!(named("physics"), Some(false));
    assert_eq!(named("cs"), Some(true));
    // It is a 3Q course, so no search made in 1Q reaches it: not its rows, not
    // its name typed, not its code pasted.
    let search = |action: Value, input: &str| {
        let request = json!({"year":2026,"term":"2026-1Q","includeIneligible":true,
            "input":input,"action":action});
        finder(&workspace, physics, serde_json::from_value(request).unwrap())
    };
    let first = search(Value::Null, "");
    assert_eq!((first.stored, first.total), (0, 0));
    assert_eq!(outside(search(Value::Null, "物理")), None);
    let code = text(&physics[0], "code");
    let pasted = search(json!({"kind":"paste","text":format!("{code} ZZZ.Z999")}), "");
    assert!(pasted.pasted.is_empty());
    assert_eq!(pasted.other_quarter_codes, [code]);
    assert_eq!(pasted.missing_codes, ["ZZZ.Z999"]);
    let excluded = finder(&workspace, &courses, request(json!(["!400番台"]), ""));
    assert!(excluded.rows.is_empty());
}

/// The study guide marks offerings for the person's cohort and department by
/// exact code: its printed code, its `codeAlias`, or another code of the same
/// subject in the registry (`d/ty6xqz`). An EPS student of 2025 sees the B○
/// of EPS.P201 on PHY.M204, the code the course is taught under; a student of
/// another department does not. Every file is Isct-Data's.
#[test]
#[ignore = "needs Isct-Data in ISCT_DATA_DIR"]
fn isct_data_study_guide_marks_reach_offerings_through_code_aliases_and_subjects() {
    let guide =
        serde_json::from_str::<subscriptions::Departments>(&isct_data("departments-v2/2025.json"))
            .unwrap();
    // The rows as `apply_reference` stores them.
    let rows: Vec<Value> = guide
        .departments
        .iter()
        .flat_map(|department| {
            department.recommended.iter().map(|row| {
                let mut value = serde_json::to_value(row).unwrap();
                value["admissionYear"] = json!(guide.admission_year);
                value["departmentId"] = json!(department.id);
                value
            })
        })
        .collect();
    let registry = serde_json::from_str::<subscriptions::SubjectRegistry>(&isct_data(
        "subjects/v1/subjects.json",
    ))
    .unwrap();
    let subjects = || {
        SubjectIndex::new(
            registry
                .subjects
                .iter()
                .map(|subject| (subject.id.clone(), subject.merged_into.clone()))
                .collect(),
            registry
                .subjects
                .iter()
                .flat_map(|subject| {
                    subject
                        .codes
                        .iter()
                        .map(|code| (code.clone(), subject.id.clone()))
                })
                .collect(),
        )
    };
    let file = serde_json::from_str::<subscriptions::CourseFile>(&isct_data(
        "courses/2026/undergraduate-1.json",
    ))
    .unwrap();
    let offerings: Vec<Value> = file
        .offerings
        .iter()
        .map(|offering| offering.row(2026, "undergraduate-1"))
        .collect();
    let page = |department: &str| {
        let workspace = json!({
            "currentTerm":"2026-1Q", "settings":{"departmentId":department},
            "academicProfile":{"admissionYear":2025},
            "recommendedCourses":rows, "courses":[], "memberships":[], "planItems":[]
        });
        let request = serde_json::from_value(json!({
            "year":2026, "term":"2026-1Q", "includeIneligible":true,
            "keys":[], "input":"PHY.M204", "limit":1000
        }))
        .unwrap();
        finder_page(&typed(&workspace), stored(&offerings), subjects(), request).unwrap()
    };
    let mark = |page: &FinderPage| {
        page.rows
            .iter()
            .find(|row| text(&row.course, "code") == "PHY.M204")
            .map(|row| {
                row.recommended
                    .as_ref()
                    .map(|mark| (mark.group.clone(), mark.mark.clone()))
            })
    };
    assert_eq!(mark(&page("eps")), Some(Some(("B".into(), Some("recommended".into())))));
    assert_eq!(mark(&page("cs")), Some(None));
    // The registry joins codes of one subject: a syllabus's dual code names
    // one subject, which a mark on either code reaches.
    let index = subjects();
    assert_eq!(index.subject("ENT.G311"), index.subject("LAW.X301"));
    assert!(index.same_subject("LAW.X301").contains(&"ENT.G311"));
    assert_eq!(index.same_subject("NOT.A000"), ["NOT.A000"]);
}

/// The cache loads its own view of the store. The guide's list is a field of its
/// own there, which the workspaces the other tests build cannot show missing.
#[test]
fn a_search_of_the_store_shows_the_study_guide_marks() {
    let folder = crate::test_support::folder("isct-finder-marks");
    let store = DataStore::initialize_dir(folder).unwrap().0;
    let offering = json!({
        "id":"202600002", "year":2026, "quarters":["3Q"], "code":"CSC.T241",
        "title":{"en":"Systems"}, "instructors":[], "credits":{"lecture":2,"exercise":0,"lab":0},
        "instructionLanguage":"ja", "format":{"kinds":["lecture"]}, "media":{},
        "academicUnit":{}, "intensive":false, "fetchedAt":{}, "schedule":[],
        "syllabusUrl":"https://syllabus.s.isct.ac.jp/courses/202600002"
    });
    store.catalog_upsert_offerings(&[offering]).unwrap();
    store
        .put_workspace_setting("preference.departmentId", json!("cs"))
        .unwrap();
    let cache = FinderCache::default();
    let mark = |keys: Value| {
        let request = json!({"year":2026,"term":"2026-3Q","includeIneligible":true,
            "keys":keys,"input":"","limit":10});
        let page = cache
            .query(&store, serde_json::from_value(request).unwrap())
            .unwrap();
        let row = page.rows.into_iter().next()?;
        row.recommended.map(|mark| (mark.group, mark.mark))
    };
    assert_eq!(mark(json!([])), None);

    // The list arrives with a later read of the guides; the cache follows it.
    seed(
        &store,
        "recommended_courses",
        &json!({
            "id":"cohort:2026:recommended:cs:CSC.T241:A", "departmentId":"cs", "admissionYear":2026,
            "cohortYear":2026, "departmentRowId":"cohort:2026:department:cs",
            "provenance":{"source":[]}, "code":"CSC.T241", "group":"A", "mark":"required",
            "category":{"ja":"専門科目"}, "level":200, "title":{"en":"Systems"},
            "credits":{"lecture":2,"exercise":0,"lab":0}, "competencies":[], "content":[],
            "sourcePages":[12], "sourceKind":"table"
        }),
    );
    let required = Some(("A".to_owned(), Some("required".to_owned())));
    assert_eq!(mark(json!([])), required);
    assert_eq!(mark(json!(["必修"])), required);
}

/// The departments the finder and study profile list (`departments.json`)
/// are the published study guide's: the same ids, names, units and syllabus
/// scopes as Isct-Data's guide for 2026.
#[test]
#[ignore = "needs Isct-Data in ISCT_DATA_DIR"]
fn isct_data_the_listed_departments_are_the_study_guides() {
    let guide =
        serde_json::from_str::<subscriptions::Departments>(&isct_data("departments-v2/2026.json"))
            .unwrap();
    let listed = SyllabusDepartment::all();
    let mut ids: Vec<_> = listed
        .iter()
        .map(|department| department.id.as_str())
        .collect();
    let mut published: Vec<_> = guide
        .departments
        .iter()
        .map(|department| department.id.as_str())
        .collect();
    ids.sort_unstable();
    published.sort_unstable();
    assert_eq!(ids, published);
    for department in listed {
        let source = guide
            .departments
            .iter()
            .find(|source| source.id == department.id)
            .unwrap();
        assert_eq!(
            (&department.name.ja, &department.name.en),
            (&source.name.ja, &source.name.en),
            "{}",
            department.id
        );
        assert_eq!(department.unit_code, source.unit_code, "{}", department.id);
        assert_eq!(
            department.scope.as_deref(),
            Some(source.syllabus_scope.as_str()),
            "{}",
            department.id
        );
    }
}
