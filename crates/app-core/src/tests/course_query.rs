use super::*;
use crate::study_profile::CourseEligibilityStatus;
use crate::subscriptions::tests::{isct_data, offering, science};
#[test]
#[ignore = "needs Isct-Data in ISCT_DATA_DIR"]
fn isct_data_first_year_eligibility_uses_the_planned_year_and_keeps_all_course_search_visible() {
    let liberal = isct_data("courses/2026/undergraduate-7.json");
    let offerings = vec![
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

    let default = finder_page(
        &workspace,
        offerings.clone(),
        SubjectIndex::default(),
        request("2026-3Q", vec!["3Q"], false, None),
    )
    .unwrap();
    assert_eq!((default.stored, default.ineligible), (5, 4));
    assert_eq!(
        default
            .rows
            .iter()
            .map(|row| text(&row.course, "id"))
            .collect::<Vec<_>>(),
        vec!["202623928"]
    );
    assert!(default.rows[0].eligibility.is_none());
    let all = finder_page(
        &workspace,
        offerings.clone(),
        SubjectIndex::default(),
        request("2026-3Q", vec!["3Q"], true, None),
    )
    .unwrap();
    assert_eq!(all.total, 5, "explicit all-course search stays visible");
    let humanities = all
        .rows
        .iter()
        .find(|row| text(&row.course, "id") == "202600900")
        .and_then(|row| row.eligibility.clone())
        .unwrap();
    assert_eq!(
        humanities.reason,
        crate::study_profile::CourseEligibilityReason::UndergraduateFirstYearUpperLevel
    );
    // Rows come a page at a time; the count is of every match.
    let second = finder_page(
        &workspace,
        offerings.clone(),
        SubjectIndex::default(),
        FinderRequest {
            offset: 3,
            limit: 1,
            ..request("2026-3Q", vec!["3Q"], true, None)
        },
    )
    .unwrap();
    assert_eq!((second.total, second.offset), (5, 3));
    assert_eq!(
        second
            .rows
            .iter()
            .map(|row| text(&row.course, "id"))
            .collect::<Vec<_>>(),
        [text(&all.rows[3].course, "id")]
    );

    let pasted = finder_page(
        &workspace,
        offerings.clone(),
        SubjectIndex::default(),
        request(
            "2026-3Q",
            vec![],
            false,
            Some(FinderAction::Paste {
                text: "XCO.B102 CSC.T262 LAH.T202 LAW.W221 CSC.T364".into(),
            }),
        ),
    )
    .unwrap();
    assert_eq!(
        pasted
            .pasted
            .iter()
            .map(|row| text(&row.course, "id"))
            .collect::<Vec<_>>(),
        vec!["202623928"]
    );
    assert_eq!(
        pasted.ineligible_codes,
        vec!["CSC.T262", "LAH.T202", "LAW.W221", "CSC.T364"]
    );

    let second_year = finder_page(
        &workspace,
        offerings.clone(),
        SubjectIndex::default(),
        request("2027-3Q", vec![], false, None),
    )
    .unwrap();
    assert_eq!(second_year.ineligible, 0);

    let mut unknown = workspace;
    unknown["academicProfile"] = json!({});
    let unknown = finder_page(
        &unknown,
        offerings,
        SubjectIndex::default(),
        request("2026-3Q", vec![], false, None),
    )
    .unwrap();
    assert_eq!(unknown.ineligible, 0);
    assert!(unknown.rows.iter().all(|row| row
        .eligibility
        .as_ref()
        .is_some_and(|result| result.status == CourseEligibilityStatus::Unknown)));
}

#[test]
fn an_added_course_replaces_only_drafts_it_clashes_with_on_screen() {
    let addition = |id: &str, drafts: &[(&str, &str)]| {
        let courses: Vec<_> = drafts.iter().map(|(id, term)| planned(id, term)).collect();
        let plans: Vec<_> = drafts
            .iter()
            .map(|(id, term)| json!({"id":id,"termId":term,"courseId":id,"offeringId":id}))
            .collect();
        Timetable::new(&json!({"courses":courses,"planItems":plans}), "2026-3Q")
            .unwrap()
            .addition(&science(id))
    };
    let replaces = |id: &str| Addition::Replaces {
        course_ids: vec![id.to_owned()],
    };
    // The course itself, one in other periods and an intensive one stay.
    let drafts = ["202602427", "202602425", "202602444", "202602451"].map(|id| (id, "2026-3Q"));
    let same_periods = replaces("202602444");
    assert_eq!(addition("202602427", &drafts), same_periods);
    assert_eq!(addition("202602427", &drafts[..2]), Addition::Free);
    assert_eq!(addition("202602451", &drafts), Addition::Free);
    // A clash in another quarter counts only when the course is taught there,
    // and nothing is replaced outside the quarter on screen.
    let other_quarter = [drafts[2], ("202602378", "2026-4Q")];
    assert_eq!(addition("202602427", &other_quarter), same_periods);
    let both_quarters = [("202602421", "2026-3Q"), ("202602433", "2026-4Q")];
    assert_eq!(
        addition("202602404", &both_quarters[..1]),
        replaces("202602421")
    );
    assert_eq!(addition("202602404", &both_quarters), Addition::KeepsClash);
}

fn planned(id: &str, term: &str) -> Value {
    crate::workspace::planned_catalog_course(
        &science(id),
        id,
        term,
        ContentLanguage::En,
        &crate::schedule::default_teaching_periods(),
    )
    .unwrap()
}
#[test]
fn a_three_q_four_q_course_keeps_its_periods_busy_in_four_q() {
    let workspace = json!({
        "currentTerm":"2026-4Q", "settings":{},
        "courses":[planned("202602404","2026-3Q")],
        "memberships":[],
        "planItems":[
            {"id":"plan-3q","termId":"2026-3Q","courseId":"202602404"},
            {"id":"plan-4q","termId":"2026-4Q","courseId":"202602404"}
        ]
    });
    let view = finder_page(
        &workspace,
        vec![],
        SubjectIndex::default(),
        serde_json::from_value(json!({"year":2026,"term":"2026-4Q"})).unwrap(),
    )
    .unwrap();
    assert_eq!(view.context.busy.len(), 1);
    assert_eq!(
        (
            view.context.busy[0].day,
            view.context.busy[0].from,
            view.context.busy[0].to
        ),
        (2, 7, 8)
    );
}
#[test]
fn a_weekly_event_marks_the_courses_it_overlaps_without_a_course_clash() {
    let event = |term: &str, start: &str, end: &str| {
        json!({"id":format!("{term}-{start}"),"kind":"event","termId":term,"title":"Work",
            "days":[2],"startTime":start,"endTime":end})
    };
    let workspace = json!({
        "currentTerm":"2026-3Q", "settings":{}, "courses":[], "memberships":[], "planItems":[],
        // Ends as periods 3–4 start; another quarter's event does not count.
        "events":[event("2026-3Q", "10:00", "10:45"), event("2026-4Q", "10:45", "12:25")]
    });
    let view = finder_page(
        &workspace,
        vec![science("202602396"), science("202602427")],
        SubjectIndex::default(),
        serde_json::from_value(json!({"year":2026,"term":"2026-3Q"})).unwrap(),
    )
    .unwrap();
    let mut marks: Vec<_> = view
        .rows
        .iter()
        .map(|row| (text(&row.course, "id"), row.event_clash, &row.addition))
        .collect();
    marks.sort_by_key(|(id, ..)| *id);
    assert_eq!(
        marks,
        [
            ("202602396", true, &Addition::Free),
            ("202602427", false, &Addition::Free)
        ]
    );
}
#[test]
fn finder_query_grammar() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("finder-grammar.json")).unwrap();
    let ctx = FinderContext {
        current_quarter: 3,
        departments: SyllabusDepartment::all()
            .iter()
            .map(|d| d.shown(ContentLanguage::En))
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

#[test]
fn teacher_room_and_overlap_filters_run_on_the_stored_catalog() {
    let file: crate::subscriptions::CourseFile = serde_json::from_str(include_str!(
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
            &json!({"currentTerm":"2026-3Q"}),
            courses.clone(),
            SubjectIndex::default(),
            request,
        )
        .unwrap()
        .rows
    };
    let rows = search(vec!["teacher:Gondow", "room:W9", "3Q", "火3-4"]);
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
    let courses = vec![graduate.clone()];
    let view = finder_page(
        &workspace,
        courses.clone(),
        SubjectIndex::default(),
        request(json!(["400番台"]), "level:4"),
    )
    .unwrap();
    assert!(view.context.recommended.is_empty());
    assert_eq!(view.rows.len(), 1);
    let levels = finder_page(
        &workspace,
        courses,
        SubjectIndex::default(),
        request(json!([]), "level:4"),
    )
    .unwrap();
    assert!(levels.live.is_empty());
    assert!(matches!(&levels.suggestions[..],
        [Suggestion::Condition{condition, ..}] if condition.label == "400番台"));
    // A word that also names a department narrows the rows by text while it
    // is typed, and the department is still offered as a condition.
    let physics = offering(&isct_data("courses/2026/undergraduate-1.json"), "202601693");
    let typed = finder_page(
        &workspace,
        vec![graduate.clone(), physics.clone()],
        SubjectIndex::default(),
        request(json!([]), "物理"),
    )
    .unwrap();
    assert_eq!(typed.live, "物理");
    assert_eq!(
        typed
            .rows
            .iter()
            .map(|row| text(&row.course, "id"))
            .collect::<Vec<_>>(),
        ["202601693"]
    );
    assert!(typed.suggestions.iter().any(|s| matches!(
        s,
        Suggestion::Condition { condition, .. }
            if condition.r#type == "dept"
                && condition.key == "physics"
                && condition.label == "Physics"
    )));
    // A key saved under the department's Japanese name still finds it, now
    // under its English id.
    let saved = finder_page(
        &workspace,
        vec![graduate.clone()],
        SubjectIndex::default(),
        request(json!(["物理学系"]), ""),
    )
    .unwrap();
    assert_eq!(saved.factors[0].alts[0].key, "physics");
    // A course named by the typed word is still suggested when it misses a
    // chosen condition (the physics course is 3Q), marked as outside it.
    let outside = |quarter: &str| {
        let page = finder_page(
            &workspace,
            vec![physics.clone()],
            SubjectIndex::default(),
            request(json!([quarter]), "物理"),
        )
        .unwrap();
        page.suggestions.iter().find_map(|s| match s {
            Suggestion::Course { outside, .. } => Some(*outside),
            _ => None,
        })
    };
    assert_eq!(outside("3Q"), Some(false));
    assert_eq!(outside("1Q"), Some(true));
    let excluded = finder_page(
        &workspace,
        vec![graduate.clone()],
        SubjectIndex::default(),
        request(json!(["!400番台"]), ""),
    )
    .unwrap();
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
    let guide = serde_json::from_str::<crate::subscriptions::Departments>(&isct_data(
        "departments-v2/2025.json",
    ))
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
    let registry = serde_json::from_str::<crate::subscriptions::SubjectRegistry>(&isct_data(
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
    let file = serde_json::from_str::<crate::subscriptions::CourseFile>(&isct_data(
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
        finder_page(&workspace, offerings.clone(), subjects(), request).unwrap()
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
    assert_eq!(
        mark(&page("eps")),
        Some(Some(("B".into(), Some("recommended".into()))))
    );
    assert_eq!(mark(&page("cs")), Some(None));
    // The registry joins codes of one subject: a syllabus's dual code names
    // one subject, which a mark on either code reaches.
    let index = subjects();
    assert_eq!(index.subject("ENT.G311"), index.subject("LAW.X301"));
    assert!(index.same_subject("LAW.X301").contains(&"ENT.G311"));
    assert_eq!(index.same_subject("NOT.A000"), ["NOT.A000"]);
}

/// The departments the finder and study profile list (`departments.json`)
/// are the published study guide's: the same ids, names, units and syllabus
/// scopes as Isct-Data's guide for 2026.
#[test]
#[ignore = "needs Isct-Data in ISCT_DATA_DIR"]
fn isct_data_the_listed_departments_are_the_study_guides() {
    let guide = serde_json::from_str::<crate::subscriptions::Departments>(
        &crate::subscriptions::tests::isct_data("departments-v2/2026.json"),
    )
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
