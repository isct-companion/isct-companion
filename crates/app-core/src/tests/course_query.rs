use super::*;
use crate::study_profile::CourseEligibilityStatus;
fn eligibility_offering(id: &str, code: &str) -> Value {
    json!({
        "id":id, "year":2026, "code":code, "quarters":["3Q"],
        "unitCode":"342300", "title":{"en":code}, "format":{"kinds":[]}
    })
}

#[test]
fn first_year_eligibility_uses_the_planned_year_and_keeps_all_course_search_visible() {
    let offerings = vec![
        eligibility_offering("100", "CSC.T101"),
        eligibility_offering("200", "CSC.T201"),
        eligibility_offering("humanities", "LAH.T209-01"),
        eligibility_offering("law", "LAW.W221-12"),
        eligibility_offering("300", "CSC.T301"),
    ];
    let workspace = json!({
        "currentTerm":"2026-3Q",
        "academicProfile":{"admissionYear":2026,"studyEnrollments":[{
            "stage":"undergraduate","entryKind":"regular","entryGrade":1,
            "admittedTerm":"2026-1Q"
        }]},
        "settings":{"departmentId":"cs"},
        "recommendedCourses":[
            {"admissionYear":2026,"departmentId":"cs","code":"CSC.T101","group":"A"},
            {"admissionYear":2026,"departmentId":"cs","code":"CSC.T201","group":"B"}
        ],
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
        vec!["100"]
    );
    // A plainly allowed row carries no eligibility, and its guide group.
    assert!(default.rows[0].eligibility.is_none());
    assert_eq!(
        default.rows[0]
            .recommended
            .as_ref()
            .map(|r| r.group.as_str()),
        Some("A")
    );
    assert!(default.context.recommended.contains_key("CSC.T101"));
    assert!(!default.context.recommended.contains_key("CSC.T201"));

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
        .find(|row| text(&row.course, "id") == "humanities")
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
                text: "CSC.T101 CSC.T201 LAH.T209-01 LAW.W221-12 CSC.T301".into(),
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
        vec!["100"]
    );
    assert_eq!(
        pasted.ineligible_codes,
        vec!["CSC.T201", "LAH.T209-01", "LAW.W221-12", "CSC.T301"]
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
fn eligibility_does_not_guess_without_study_identity_or_course_number() {
    let upper_level = eligibility_offering("upper", "CSC.T301");
    assert_eq!(
        catalog_course_eligibility(&json!({"academicProfile":{}}), "2026-3Q", &upper_level).status,
        CourseEligibilityStatus::Unknown
    );
    let undergraduate = json!({"academicProfile":{"studyEnrollments":[{
        "stage":"undergraduate","entryKind":"regular","entryGrade":1,
        "admittedTerm":"2026-1Q"
    }]}});
    assert_eq!(
        catalog_course_eligibility(
            &undergraduate,
            "2026-3Q",
            &eligibility_offering("special", "SPECIAL")
        )
        .status,
        CourseEligibilityStatus::Unknown
    );
    assert_eq!(
        catalog_course_eligibility(
            &undergraduate,
            "2026-3Q",
            &eligibility_offering("foreign", "SPECIAL.2026")
        )
        .status,
        CourseEligibilityStatus::Unknown
    );
}

#[test]
fn replacement_ignores_same_course_and_nonweekly_results() {
    let fixture: Value =
        serde_json::from_str(include_str!("../course_query/fixtures.json")).unwrap();
    let placed = json!([
        {"code":"X.1","meetings":[{"days":[2],"periods":[3,4]}]},
        {"code":"X.2","meetings":[{"days":[2],"periods":[5,6]}]},
        {"code":"X.3","meetings":[{"days":[],"periods":[]}]},
        {"code":"CSC.T262","meetings":[{"days":[2],"periods":[3,4]}]}
    ]);
    assert_eq!(
        clashing_courses(&fixture["courses"][0], placed.as_array().unwrap())
            .iter()
            .map(|row| text(row, "code"))
            .collect::<Vec<_>>(),
        vec!["X.1"]
    );
    assert!(clashing_courses(&fixture["courses"][3], placed.as_array().unwrap()).is_empty());
}
#[test]
fn a_three_q_four_q_course_keeps_its_periods_busy_in_four_q() {
    let workspace = json!({
        "currentTerm":"2026-4Q", "settings":{},
        "courses":[{"id":"multi","termId":"2026-3Q","code":"MTH.B301",
            "meetings":[{"days":[1],"periods":[1,2]}]}],
        "memberships":[],
        "planItems":[
            {"id":"plan-3q","termId":"2026-3Q","courseId":"multi"},
            {"id":"plan-4q","termId":"2026-4Q","courseId":"multi"}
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
        (1, 1, 2)
    );
}
#[test]
fn partial_offerings_have_stable_finder_defaults() {
    let row = normalize_offering(
        json!({"id":"a","code":"ABC.A123","title":{"ja":"A"},"quarters":["3Q"],"format":{}}),
    )
    .unwrap();
    assert_eq!(row["instructionLanguage"], "other");
    assert_eq!(row["format"]["kinds"], json!([]));
    assert_eq!(total_credits(&row), 0.0);
}
#[test]
fn matches_original_typescript_finder_traces() {
    let fixture: Value =
        serde_json::from_str(include_str!("../course_query/fixtures.json")).unwrap();
    let mut context = fixture["context"].clone();
    let departments: Vec<SyllabusDepartment> =
        serde_json::from_value(context["departments"].take()).unwrap();
    // Filled below in the content language.
    context["departments"] = json!([]);
    let mut ctx: FinderContext = serde_json::from_value(context).unwrap();
    ctx.departments = departments
        .into_iter()
        .map(|department| department.shown(crate::locale::ContentLanguage::En))
        .collect();
    let indexed: Vec<_> = fixture["courses"]
        .as_array()
        .unwrap()
        .iter()
        .cloned()
        .map(|course| IndexedCourse::new(course, crate::locale::ContentLanguage::En))
        .collect();
    let courses: Vec<_> = indexed.iter().collect();
    // Rows read in the content language; the traces predate that and name
    // each row's course by its id here.
    let by_id = |rows: Value| {
        let mut rows = rows;
        for row in rows.as_array_mut().into_iter().flatten() {
            if row["course"].is_object() {
                row["course"] = row["course"]["id"].clone();
            }
        }
        rows
    };
    // The traces predate row views: a course suggestion was the course itself.
    let row = |c: &IndexedCourse| FinderRowView {
        course: c.course.clone(),
        matched: Vec::new(),
        placed: false,
        clash: false,
        replaces: Vec::new(),
        credits: 0.,
        eligibility: None,
        recommended: None,
    };
    let traced = |suggestions: Vec<Suggestion>| {
        suggestions
            .into_iter()
            .map(|suggestion| match suggestion {
                Suggestion::Course { row } => json!({"kind":"course","course":row.course}),
                other => json!(other),
            })
            .collect::<Vec<_>>()
    };
    for (index, case) in fixture["cases"].as_array().unwrap().iter().enumerate() {
        let mut ctx = ctx.clone();
        let input = &case["input"];
        if input["bare"] == true {
            ctx.recommended.clear();
        }
        let keys: Vec<String> =
            serde_json::from_value(input.get("keys").cloned().unwrap_or(json!([]))).unwrap();
        let factors = factors_of(&keys, &ctx);
        let actual = match text(case, "kind") {
            "condition" => serde_json::to_value(condition(text(input, "word"), &ctx)).unwrap(),
            "factors" => serde_json::to_value(factors).unwrap(),
            "run" => json!(run(&courses, &factors.factors, &ctx, "")
                .into_iter()
                .map(|m| json!({"course":m.course.course,"matched":m.matched}))
                .collect::<Vec<_>>()),
            "suggest" => json!(traced(suggest(
                text(input, "input"),
                &keys,
                &courses,
                &ctx,
                &row
            ))),
            "live" => json!(live_text(text(input, "input"), &ctx)),
            other => panic!("unknown trace {other}"),
        };
        let (actual, expected) = match text(case, "kind") {
            "run" | "suggest" => (by_id(actual), by_id(case["expected"].clone())),
            _ => (actual, case["expected"].clone()),
        };
        assert_eq!(actual, expected, "case {index}: {}", case["input"]);
    }
}

#[test]
fn teacher_room_and_overlap_filters_run_on_the_stored_catalog() {
    let context = FinderContext::default();
    let keys = ["teacher:Tanaka", "room:W9", "3Q", "火3-4"].map(str::to_string);
    let factors = factors_of(&keys, &context).factors;
    let course = |id: &str, teacher: &str, room: &str, periods: [u8; 2]| {
        json!({
            "id":id,"code":id,"quarters":["3Q"],"title":{"ja":id},
            "instructors":[{"en":teacher}],
            "schedule":[{"kind":"weekly","day":2,"periods":periods,"room":{"ja":room}}]
        })
    };
    let courses = [
        course("match", "TANAKA", "W9-324", [1, 4]),
        course("wrong-room", "Tanaka", "M-B07", [3, 4]),
        course("wrong-time", "Tanaka", "W9-324", [5, 6]),
        course("wrong-teacher", "Suzuki", "W9-324", [3, 4]),
    ];
    let courses =
        courses.map(|course| IndexedCourse::new(course, crate::locale::ContentLanguage::En));
    let rows = run(&courses.iter().collect::<Vec<_>>(), &factors, &context, "");
    let rows: Vec<_> = rows.iter().map(|m| &m.course.course).collect();
    assert_eq!(
        rows.iter().map(|row| text(row, "id")).collect::<Vec<_>>(),
        vec!["match"]
    );
    // The filters matched either language; the row the shell shows reads in
    // the content language, the Japanese-only title and room included.
    assert_eq!(rows[0]["title"], "match");
    assert_eq!(rows[0]["instructors"], json!(["TANAKA"]));
    assert_eq!(rows[0]["schedule"][0]["room"], "W9-324");
}

#[test]
fn official_filters_come_from_the_form_and_marks_need_a_chosen_department() {
    let mut workspace = json!({"currentTerm":"2026-3Q", "settings":{},"courses":[],"memberships":[],"planItems":[],
    "recommendedCourses":[{"code":"FAKE.T400","group":"A"}],
    "kyomuSearchOptions":[
        {"id":"ctl00_ContentPlaceHolder1_cblKamokuCodeSeries_0","value":"on","label":"400","family":"level"},
        {"id":"drpKamokuKbnMidashiSenmon","value":"121100","label":"研究関連科目","family":"category"}
    ]});
    let request = |keys: Value, input: &str| {
        serde_json::from_value(json!({
            "year":2026,"term":"2026-3Q","keys":keys,"input":input
        }))
        .unwrap()
    };
    let courses = vec![eligibility_offering("fresh", "CSC.T401")];
    let view = finder_page(
        &workspace,
        courses.clone(),
        SubjectIndex::default(),
        request(json!(["400", "研究関連科目"]), "400"),
    )
    .unwrap();
    // With no department chosen, no study guide row marks anything.
    assert!(view.context.recommended.is_empty());
    // Official form choices match the stored row locally.
    assert_eq!(view.rows.len(), 1);
    workspace["kyomuSearchOptions"].as_array_mut().unwrap().extend([
        json!({"id":"graduate_level","value":"live-600","label":"600","family":"level"}),
        json!({"id":"graduate_period","value":"live-12","label":"12時限","family":"start"}),
        json!({"id":"graduate_language","value":"live-en","label":"英語","family":"language"}),
        json!({"id":"future_filter","value":"live-new","label":"新しい授業形式","family":"other"}),
    ]);
    let categories = finder_page(
        &workspace,
        courses.clone(),
        SubjectIndex::default(),
        request(json!([]), ""),
    )
    .unwrap();
    assert!(categories.suggestions.iter().any(
        |suggestion| matches!(suggestion, Suggestion::Category { key, .. } if key == "level:")
    ));
    let levels = finder_page(
        &workspace,
        courses.clone(),
        SubjectIndex::default(),
        request(json!([]), "level:6"),
    )
    .unwrap();
    assert!(levels.live.is_empty());
    assert_eq!(levels.suggestions.len(), 1);
    assert!(
        matches!(&levels.suggestions[0], Suggestion::Condition {condition, ..} if condition.label == "600")
    );
    assert!(finder_page(
        &workspace,
        courses.clone(),
        SubjectIndex::default(),
        request(json!([]), "level:500")
    )
    .unwrap()
    .suggestions
    .is_empty());
    // Switching form metadata removes unsupported graduate suggestions, without
    // hardcoding an undergraduate/graduate range in the product vocabulary.
    workspace["kyomuSearchOptions"][0]["label"] = json!("100");
    let view = finder_page(
        &workspace,
        courses,
        SubjectIndex::default(),
        request(json!([]), "400"),
    )
    .unwrap();
    assert!(!view.suggestions.iter().any(
        |s| matches!(s, Suggestion::Condition{condition,..} if condition.r#type == "official-level")
    ));
    assert!(!view.context.recommended.contains_key("FAKE.T400"));
    // A word that also names a department narrows the rows by text while it
    // is typed, and the department is still offered as a condition.
    let physics = json!({"id":"physics","year":2026,"code":"PHY.Q201","quarters":["3Q"],
        "title":{"ja":"物理学演習"},"format":{"kinds":[]}});
    let typed = finder_page(
        &workspace,
        vec![eligibility_offering("fresh", "CSC.T401"), physics],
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
        ["physics"]
    );
    assert!(typed.suggestions.iter().any(|s| matches!(
        s,
        Suggestion::Condition { condition, .. }
            if condition.r#type == "dept" && condition.label == "物理学系"
    )));
    assert!(finder_page(
        &workspace,
        vec![],
        SubjectIndex::default(),
        request(json!(["!100"]), "")
    )
    .is_err());
}

/// The study guide marks offerings for the person's cohort and department by
/// exact code: its printed code, its `codeAlias`, or another code of the same
/// subject in the registry (`d/ty6xqz`). An EPS student of 2025 sees the B○
/// of EPS.P201 on PHY.M204, the code the course is taught under; a student of
/// another department does not. Every file is Isct-Data's.
#[test]
#[ignore = "needs Isct-Data in ISCT_DATA_DIR"]
fn isct_data_study_guide_marks_reach_offerings_through_code_aliases_and_subjects() {
    use crate::subscriptions::tests::isct_data;
    let guide =
        crate::subscriptions::validate_departments(&isct_data("departments-v2/2025.json")).unwrap();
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
    let registry =
        crate::subscriptions::validate_subjects(&isct_data("subjects/v1/subjects.json")).unwrap();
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
    let file = crate::subscriptions::validate_course_file(
        &isct_data("courses/2026/undergraduate-1.json"),
        2026,
        "undergraduate-1",
    )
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
    let guide = crate::subscriptions::validate_departments(
        &crate::subscriptions::tests::isct_data("departments-v2/2026.json"),
    )
    .unwrap();
    let listed = SyllabusDepartment::all().unwrap();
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
    for department in &listed {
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
