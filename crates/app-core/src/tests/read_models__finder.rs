use super::*;
use app_local::{
    ingest::subscriptions,
    test_support::{isct_data, offering, science},
};
use app_rules::schedule::course_scope::PlanState;
use app_rules::{
    finder::{
        add_refusal, FinderAction, FinderClash, FinderLevels, FinderRowView, RowStanding,
        Suggestion,
    },
    school::{departments::SyllabusDepartment, subjects::SubjectIndex},
    workspace::{records::text_or_empty as text, study_profile::CourseEligibilityStatus},
};
use serde_json::json;
use std::collections::BTreeMap;

fn finder(workspace: &Value, offerings: &[Value], request: FinderRequest) -> FinderPage {
    finder_page(workspace, offerings.to_vec(), SubjectIndex::default(), request).unwrap()
}

/// `rows` of the document's `field` with the fields the store writes, which
/// the rules read every row of that list by (`workspace::rows`).
fn stored(field: &str, rows: Value) -> Value {
    let defaults = match field {
        "courses" => json!({
            "kind":"course", "title":"", "instructor":"", "credits":0, "color":"#526e91",
            "creditSplit":{"lecture":0,"exercise":0,"lab":0}, "instructionLanguage":"ja",
            "source":{"provider":"school"}, "meetings":[]
        }),
        "memberships" => {
            json!({"kind":"membership","status":"registered","evidence":{"provider":"school"}})
        }
        "planItems" => json!({"kind":"plan-item","state":"planned"}),
        field => panic!("no defaults for {field}"),
    };
    let meta = json!({"rev":1,"updatedAt":"2026-04-01T00:00:00Z","updatedBy":"test"});
    let meeting = json!({"days":[],"periods":[],"startTime":"","endTime":"","room":""});
    let fill = |base: &Value, row: &Value| {
        let mut full = base.clone();
        for (key, value) in row.as_object().into_iter().flatten() {
            full[key] = value.clone();
        }
        full
    };
    rows.as_array()
        .into_iter()
        .flatten()
        .map(|row| {
            let mut full = fill(&fill(&defaults, &meta), row);
            if let Some(meetings) = full["meetings"].as_array_mut() {
                for each in meetings {
                    *each = fill(&meeting, each);
                }
            }
            full
        })
        .collect()
}

fn ids(rows: &[FinderRowView]) -> Vec<&str> {
    rows.iter().map(|row| text(&row.course, "id")).collect()
}

fn extend_stored(workspace: &mut Value, field: &str, rows: Value) {
    let items = stored(field, rows);
    workspace[field]
        .as_array_mut()
        .unwrap()
        .extend(items.as_array().cloned().unwrap_or_default());
}

fn finder_catalog(year: u16, offerings: Vec<Value>, workspace: &Value) -> FinderCatalog {
    FinderCatalog::new(
        [year; 4],
        offerings,
        SubjectIndex::default(),
        &Rooms::new(Arc::default(), ContentLanguage::of(workspace)),
    )
}

fn required_view(workspace: &Value, catalog: &FinderCatalog, request: Value) -> RequiredCourses {
    let term = request["term"].as_str().unwrap().to_owned();
    let personal = FinderPersonal::new(workspace, catalog, &term).unwrap();
    let request = serde_json::from_value(request).unwrap();
    required_courses(workspace, catalog, &personal, &request).unwrap()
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
        opened: None,
    };

    let default = finder(&workspace, &offerings, request("2026-3Q", vec!["3Q"], false, None));
    assert_eq!((default.stored, default.ineligible), (5, 4));
    assert_eq!(ids(&default.rows), vec!["202623928"]);
    assert!(default.rows[0].eligibility.is_none());
    let all = finder(&workspace, &offerings, request("2026-3Q", vec!["3Q"], true, None));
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
            ..request("2026-3Q", vec!["3Q"], true, None)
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

    let second_year = finder(&workspace, &offerings, request("2027-3Q", vec![], false, None));
    assert_eq!(second_year.ineligible, 0);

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
        workspace,
        offerings,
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
        &["202602427", "202602425", "202602444", "202602451"].map(|id| (id, "2026-3Q")),
    );
    let rows = clashes(&same_quarter, vec![science("202602427"), science("202602451")], &[]);
    assert_eq!(rows["202602427"], ["202602444"]);
    assert!(rows["202602451"].is_empty());

    // 202602404 runs in 3Q and 4Q, so it counts in both; a 3Q course does
    // not meet what 4Q holds.
    let both = drafts("2026-3Q", &[("202602421", "2026-3Q"), ("202602433", "2026-4Q")]);
    let rows = clashes(&both, vec![science("202602404"), science("202602427")], &[]);
    assert_eq!(rows["202602404"], ["202602421", "2026-4Q 202602433"]);
    assert!(rows["202602427"].is_empty());

    // Seen from 1Q, a 3Q course counts against 3Q, where an add puts it, and
    // is on the timetable once 3Q has it.
    let from_first = drafts("2026-1Q", &[("202602444", "2026-3Q"), ("202602421", "2026-3Q")]);
    let page = finder_page(
        &from_first,
        vec![science("202602427"), science("202602421")],
        SubjectIndex::default(),
        serde_json::from_value(json!({"year":2026,"term":"2026-1Q"})).unwrap(),
    )
    .unwrap();
    assert_eq!(page.placed_offering_ids, ["202602421"]);
    let row = |id: &str| page.rows.iter().find(|row| row.course["id"] == id).unwrap();
    assert_eq!(row("202602427").clashes[0].term_id.as_deref(), Some("2026-3Q"));

    // Added in 3Q, it holds its slot in 4Q too, and a search for free slots
    // leaves out both it and what clashes with it.
    let placed = drafts("2026-4Q", &[("202602404", "2026-3Q"), ("202602404", "2026-4Q")]);
    let offerings = || vec![science("202602404"), science("202602433")];
    assert_eq!(clashes(&placed, offerings(), &[])["202602433"], ["202602404"]);
    assert!(clashes(&placed, offerings(), &["空き"]).is_empty());

    // Results are grouped by how they stand, what clashes before what is on
    // the timetable. A subject planned in another quarter, one taken in a
    // quarter that is over and awaiting its grade, and one passed already
    // come after, never to add; the first two name their quarters.
    let mut passed = drafts(
        "2026-3Q",
        &[
            ("202602444", "2026-3Q"),
            ("202602404", "2026-4Q"),
            ("202602421", "2026-1Q"),
        ],
    );
    passed["grades"] = json!([{"id":"g","code":science("202602451")["code"],"result":"80"}]);
    passed["memberships"] =
        stored("memberships", json!([{"id":"m","courseId":"202602421","termId":"2026-1Q"}]));
    // A search of 3Q, with what else it is asked.
    let search = |asked: Value| {
        let mut request = json!({"year":2026,"term":"2026-3Q"});
        request
            .as_object_mut()
            .unwrap()
            .extend(asked.as_object().unwrap().clone());
        let offerings = [
            "202602451",
            "202602444",
            "202602427",
            "202602404",
            "202602421",
        ];
        finder_page(
            &passed,
            offerings.map(science).to_vec(),
            SubjectIndex::default(),
            serde_json::from_value(request).unwrap(),
        )
        .unwrap()
    };
    let page = search(json!({}));
    let standing = |row: &FinderRowView| {
        let id = text(&row.course, "id").to_owned();
        (id, row.standing, row.terms.clone())
    };
    let none = Vec::<String>::new;
    assert_eq!(
        page.rows.iter().map(standing).collect::<Vec<_>>(),
        [
            ("202602427".into(), RowStanding::Clash, none()),
            ("202602444".into(), RowStanding::Placed, none()),
            ("202602404".into(), RowStanding::Planned, vec!["2026-4Q".into()]),
            ("202602421".into(), RowStanding::Awaiting, vec!["2026-1Q".into()]),
            ("202602451".into(), RowStanding::Passed, none()),
        ]
    );
    let counts: Vec<_> = page.standings.iter().map(|group| group.count).collect();
    assert_eq!(counts, [1, 1, 1, 1, 1]);

    // The class open in the syllabus panel stands as the list has it when a
    // search leaves it out; one the year's timetable lacks is none.
    for (id, standing) in [
        ("202602421", RowStanding::Awaiting),
        ("202602451", RowStanding::Passed),
        ("202602427", RowStanding::Clash),
    ] {
        let page = search(json!({"input":"no such course","opened":id}));
        assert!(page.rows.is_empty());
        assert_eq!(page.opened.map(|row| row.standing), Some(standing));
    }
    assert!(search(json!({"opened":"202602999"})).opened.is_none());
}

/// A year with nothing published is planned from the one before: an empty 2027
/// quarter finds the 2026 courses, takes one, and leaves 2026 as it was. Once
/// 2027 publishes a quarter, that quarter alone changes over.
#[test]
fn a_quarter_not_published_yet_is_planned_from_the_year_before() {
    use crate::workspace::{tests::mutate, WorkspaceService};
    use app_rules::schedule::occurrence::scheduled_courses;
    let store = app_local::test_support::data("finder-next-year");
    store
        .catalog_upsert_offerings(&["202602427", "202602444"].map(science))
        .unwrap();
    let service = WorkspaceService::new(store.clone());
    let cache = FinderCache::default();
    let search = || {
        let request = json!({"year":2027,"term":"2027-3Q","keys":["3Q"]});
        cache
            .query(&store, serde_json::from_value(request).unwrap())
            .unwrap()
    };
    let empty = search();
    assert_eq!((empty.catalog_years[2], empty.stored, empty.total), (2026, 2, 2));
    assert!(empty.placed_offering_ids.is_empty());

    let added = mutate(&service, add_rows("2027-3Q", &[science("202602427")]));
    let planned = scheduled_courses(&added.workspace, "2027-3Q");
    assert_eq!(planned.len(), 1);
    assert_eq!(planned[0].offering_id.as_deref(), Some("202602427"));
    assert!(scheduled_courses(&added.workspace, "2026-3Q").is_empty());

    // A search of the other year in between leaves neither year's prepared
    // context showing the other's plan.
    let request = json!({"year":2026,"term":"2026-3Q","keys":["3Q"]});
    let other_year = cache
        .query(&store, serde_json::from_value(request).unwrap())
        .unwrap();
    assert!(other_year.placed_offering_ids.is_empty());
    let after = search();
    assert_eq!(after.placed_offering_ids, ["202602427"]);
    let other = after
        .rows
        .iter()
        .find(|row| row.course["id"] == "202602444")
        .unwrap();
    assert_eq!(other.clashes.len(), 1);

    let published = |id: &str, quarters: &[&str], timed: bool| {
        let mut row = science("202602427");
        row["id"] = id.into();
        row["year"] = 2027.into();
        row["quarters"] = json!(quarters);
        if !timed {
            row["schedule"] = json!([{"kind":"tba"}]);
        }
        row
    };
    let listed = || {
        let request = json!({"year":2027,"term":"2027-3Q","keys":[]});
        let page = cache
            .query(&store, serde_json::from_value(request).unwrap())
            .unwrap();
        let mut ids: Vec<_> = page
            .rows
            .iter()
            .map(|row| row.course["id"].as_str().unwrap().to_owned())
            .collect();
        ids.sort();
        (page.catalog_years, ids)
    };
    // 1Q is out, and 3Q is listed without its class times.
    let early = [
        published("202700001", &["1Q"], true),
        published("202700003", &["3Q"], false),
    ];
    store.catalog_upsert_offerings(&early).unwrap();
    let (years, ids) = listed();
    assert_eq!((years[0], years[2]), (2027, 2026));
    assert_eq!(ids, ["202602427", "202602444", "202700001"]);
    // Half of last year's 3Q courses have times: 3Q is 2027's own.
    store
        .catalog_upsert_offerings(&[published("202700003", &["3Q"], true)])
        .unwrap();
    let (years, ids) = listed();
    assert_eq!((years[0], years[2]), (2027, 2027));
    assert_eq!(ids, ["202700001", "202700003"]);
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
    let mut course = app_rules::merge::catalog::planned_catalog_course(
        &science(id),
        id,
        term,
        ContentLanguage::En,
        &app_rules::workspace::periods::default_teaching_periods(),
    )
    .unwrap();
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
    // chosen condition (the physics course is 3Q), marked as outside it.
    let outside = |quarter: &str| {
        let page =
            finder(&workspace, std::slice::from_ref(&physics), request(json!([quarter]), "物理"));
        page.suggestions.iter().find_map(|s| match s {
            Suggestion::Course { outside, .. } => Some(*outside),
            _ => None,
        })
    };
    assert_eq!(outside("3Q"), Some(false));
    assert_eq!(outside("1Q"), Some(true));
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
    assert_eq!(mark(&page("eps")), Some(Some(("B".into(), Some("recommended".into())))));
    assert_eq!(mark(&page("cs")), Some(None));
    // The registry joins codes of one subject: a syllabus's dual code names
    // one subject, which a mark on either code reaches.
    let index = subjects();
    assert_eq!(index.subject("ENT.G311"), index.subject("LAW.X301"));
    // So a dual-coded class is a class of that one subject, named once.
    assert_eq!(index.subjects_of("ENT.G311(LAW.X301)-01"), [index.subject("ENT.G311").unwrap()]);
    assert!(index.same_subject("LAW.X301").contains(&"ENT.G311"));
    assert_eq!(index.same_subject("NOT.A000"), ["NOT.A000"]);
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

/// The search's quarter is the timetable's beside it: in December (4Q),
/// planning 3Q, `curr` and the first suggestion name 3Q.
#[test]
fn the_current_quarter_is_the_one_on_screen_not_today() {
    let offerings = [
        class("202600031", "TSE.A201", "3Q", Some((1, [1, 2]))),
        class("202600032", "TSE.A202", "4Q", Some((1, [1, 2]))),
    ];
    let workspace = json!({
        "currentTerm":"2026-4Q", "courses":[], "memberships":[], "planItems":[]
    });
    let search = |keys: Value| {
        let request = serde_json::from_value::<FinderRequest>(json!({
            "year":2026, "term":"2026-3Q", "keys":keys, "includeIneligible":true
        }))
        .unwrap();
        finder(&workspace, &offerings, request)
    };
    let page = search(json!(["curr"]));
    assert_eq!(ids(&page.rows), ["202600031"]);
    assert_eq!(page.factors[0].alts[0].label, "3Q");
    let open = search(json!([]));
    assert!(matches!(
        open.suggestions.first(),
        Some(Suggestion::Condition { key, condition, .. })
            if key == "curr" && condition.label == "3Q"
    ));
}

/// The level buttons, a setting of the device, keep a search to 100 to 300
/// level courses, to 400 and up, or to both.
#[test]
fn the_level_buttons_keep_a_search_to_their_levels() {
    let offerings = [
        class("202600021", "TSE.A201", "3Q", Some((1, [1, 2]))),
        class("202600022", "TSE.C401", "3Q", Some((2, [1, 2]))),
    ];
    let search = |levels: Value| {
        let workspace = json!({
            "currentTerm":"2026-3Q", "settings":{"finderLevels":levels},
            "courses":[], "memberships":[], "planItems":[]
        });
        let request = serde_json::from_value::<FinderRequest>(json!({
            "year":2026, "term":"2026-3Q", "includeIneligible":true, "limit":10
        }))
        .unwrap();
        let page = finder(&workspace, &offerings, request);
        (page.levels, ids(&page.rows).join(" "))
    };
    assert_eq!(search(Value::Null), (FinderLevels::All, "202600021 202600022".into()));
    assert_eq!(search(json!("lower")), (FinderLevels::Lower, "202600021".into()));
    assert_eq!(search(json!("upper")), (FinderLevels::Upper, "202600022".into()));
}

/// A stored offering as another class: its id, code, quarter and slot.
fn class(id: &str, code: &str, quarter: &str, slot: Option<(u8, [u8; 2])>) -> Value {
    let mut row = science("202602427");
    row["id"] = id.into();
    row["code"] = code.into();
    row["quarters"] = json!([quarter]);
    row["schedule"] = match slot {
        Some((day, periods)) => json!([{"kind":"weekly","day":day,"periods":periods}]),
        None => json!([{"kind":"tba"}]),
    };
    row
}

/// A store holding `offerings`, with the drafts of `planned` in 2026.
fn planned_year(name: &str, offerings: &[Value], planned: &[&str]) -> (DataStore, FinderCache) {
    let store = app_local::test_support::data(name);
    store.catalog_upsert_offerings(offerings).unwrap();
    let chosen = offerings
        .iter()
        .filter(|row| planned.contains(&text(row, "id")));
    plan(&store, "2026-1Q", chosen.cloned().collect());
    (store, FinderCache::default())
}

/// Plans the stored offerings `rows` from `term` (`add_ids`).
fn add_rows(term: &str, rows: &[Value]) -> crate::workspace::WorkspaceIntent {
    let ids: Vec<_> = rows.iter().map(|row| text(row, "id")).collect();
    crate::workspace::tests::add_ids(term, &ids)
}

/// Plans `offerings` from `term` as chosen. A quarter that has begun by
/// today would take them as attended instead (`PlanState::new_in`).
fn plan(store: &DataStore, term: &str, offerings: Vec<Value>) {
    use crate::workspace::{tests::mutate, PlanEdit, WorkspaceIntent, WorkspaceService};
    let service = WorkspaceService::new(store.clone());
    let ids: Vec<_> = offerings
        .iter()
        .map(|row| text(row, "id").to_owned())
        .collect();
    mutate(&service, add_rows(term, &offerings));
    let workspace = service.read_back().unwrap().workspace;
    for plan in workspace["planItems"].as_array().unwrap() {
        if plan["deletedAt"].is_null() && ids.iter().any(|id| plan["offeringId"] == id.as_str()) {
            mutate(
                &service,
                WorkspaceIntent::EditPlan {
                    edit: PlanEdit::Mark {
                        course_id: text(plan, "courseId").to_owned(),
                        term_id: text(plan, "termId").to_owned(),
                        state: PlanState::Planned,
                        sets_aside: None,
                    },
                },
            );
        }
    }
}

/// A wellness practical's class is half a credit: any two of a year make
/// one, whatever their names, one alone earns nothing and is flagged, and
/// the group's lecture stays a whole credit in one quarter. A practical's
/// class stays open to add whether another is planned or passed, and an add
/// is held to the same standings as a search (`add_refusal`). A class
/// attended without registering earns nothing, and a new draft of a quarter
/// that has begun starts as one.
#[test]
fn a_wellness_practical_earns_its_credit_in_pairs_and_flags_a_class_alone() {
    use crate::workspace::{tests::mutate, PlanEdit, WorkspaceIntent, WorkspaceService};
    let wellness = |id: &str, code: &str, quarter: &str, credits: Value| {
        let mut row = class(id, code, quarter, Some((3, [1, 2])));
        row["credits"] = credits;
        row
    };
    let practical = json!({"lecture":0.0,"exercise":0.0,"lab":1.0});
    let offerings = [
        wellness("202600011", "LAW.W121-02", "1Q", practical.clone()),
        // Another practical's class pairs it all the same.
        wellness("202600012", "LAW.W221-15", "2Q", practical.clone()),
        wellness(
            "202600013",
            "LAW.W101-08",
            "2Q",
            json!({"lecture":1.0,"exercise":0.0,"lab":0.0}),
        ),
        {
            let mut row = class("202600014", "LAW.W121-05", "1Q", Some((4, [1, 2])));
            row["credits"] = practical;
            row
        },
    ];
    let (store, cache) = planned_year("wellness-pairs", &offerings, &["202600011", "202600013"]);
    let request = || serde_json::from_value(json!({"term":"2026-1Q"})).unwrap();
    let alone = cache.year_plan(&store, request()).unwrap();
    let credits = |plan: &YearPlan| [plan.quarters[0].credits, plan.quarters[1].credits];
    assert_eq!(credits(&alone), [0.0, 1.0]);
    let unpaired: Vec<_> = alone
        .unpaired
        .iter()
        .map(|class| class.term_id.as_str())
        .collect();
    assert_eq!(unpaired, ["2026-1Q"]);
    // Neither a class of the practical planned nor one passed keeps another
    // from being added: classes count in pairs. The lecture is the one class
    // of its subject.
    let service = WorkspaceService::new(store.clone());
    let mut passed = (*service.read_back().unwrap().workspace).clone();
    passed["grades"] = json!([{"id":"g","code":"LAW.W121-01","result":"80",
        "completed":"2025","quarter":"1Q"},{"id":"h","code":"LAW.W101-02",
        "result":"75","completed":"2025","quarter":"2Q"}]);
    let search = json!({"year":2026,"term":"2026-1Q"});
    let page = finder_page(
        &passed,
        offerings.to_vec(),
        SubjectIndex::default(),
        serde_json::from_value(search).unwrap(),
    )
    .unwrap();
    let row = |id: &str| page.rows.iter().find(|row| text(&row.course, "id") == id);
    let other = row("202600014").unwrap();
    assert_eq!((other.standing, other.one_class_of.len()), (RowStanding::Open, 0));
    assert_eq!(row("202600013").unwrap().one_class_of, ["LAW.W101"]);
    let refusal = |offering: &Value| {
        add_refusal(&passed, &SubjectIndex::default(), "2026-1Q", std::slice::from_ref(offering))
            .unwrap()
    };
    assert_eq!(refusal(&offerings[3]), None);
    let mut lecture = offerings[2].clone();
    lecture["id"] = json!("202600015");
    lecture["code"] = json!("LAW.W101-09");
    assert!(refusal(&lecture).is_some_and(|why| why.contains("passed")));

    plan(&store, "2026-2Q", vec![offerings[1].clone()]);
    let paired = cache.year_plan(&store, request()).unwrap();
    assert_eq!(credits(&paired), [0.5, 1.5]);
    assert!(paired.unpaired.is_empty());

    // The lecture attended without registering earns nothing, and stays on
    // the timetable as a class held.
    let workspace = service.read_back().unwrap().workspace;
    let lecture = workspace["planItems"]
        .as_array()
        .unwrap()
        .iter()
        .find(|plan| plan["offeringId"] == "202600013" && plan["deletedAt"].is_null())
        .unwrap()["courseId"]
        .clone();
    mutate(
        &service,
        WorkspaceIntent::EditPlan {
            edit: PlanEdit::Mark {
                course_id: lecture.as_str().unwrap().to_owned(),
                term_id: "2026-2Q".into(),
                state: PlanState::Attending,
                sets_aside: None,
            },
        },
    );
    let attended = cache.year_plan(&store, request()).unwrap();
    assert_eq!(credits(&attended), [0.5, 0.5]);
    assert_eq!(attended.quarters[1].attending, 1);

    // A draft starts as attended in a quarter that has begun, and as a plan
    // in a later one.
    let workspace = service.read_back().unwrap().workspace;
    let today = workspace["currentTerm"].as_str().unwrap().to_owned();
    assert_eq!(PlanState::new_in(&workspace, &today), PlanState::Attending);
    assert_eq!(PlanState::new_in(&workspace, "2099-1Q"), PlanState::Planned);
}

#[test]
fn required_courses_take_the_free_class_and_leave_settled_ones_alone() {
    let offerings = [
        class("202600001", "TSE.A201-01", "1Q", Some((1, [1, 2]))),
        class("202600002", "TSE.A201-02", "1Q", Some((2, [1, 2]))),
        class("202600003", "TSE.A202", "1Q", Some((1, [1, 2]))),
        class("202600004", "TSE.A203", "1Q", Some((4, [1, 2]))),
        class("202600005", "TSE.A204", "3Q", Some((4, [1, 2]))),
        class("202600006", "TSE.A205", "1Q", None),
        class("202600007", "TSE.A301", "1Q", Some((5, [1, 2]))),
        class("202600008", "TSE.A208", "2Q", Some((3, [3, 4]))),
    ];
    let guide = |code: &str, level: u16, mark: &str| {
        json!({"departmentId":"transdisciplinary","admissionYear":2025,"code":code,
               "level":level,"mark":mark,"title":{"en":code},"credits":{"lecture":2.0}})
    };
    let workspace = json!({
        "currentTerm":"2025-4Q",
        "academicProfile":{"admissionYear":2025},
        "settings":{"departmentId":"transdisciplinary"},
        "courses":stored("courses", json!([
            {"id":"planned","code":"TSE.A204","termId":"2026-3Q","offeringId":"202600005"},
            {"id":"heard","code":"TSE.A208","termId":"2026-2Q","offeringId":"202600008"}
        ])),
        "memberships":[],
        "planItems":stored("planItems", json!([
            {"id":"p","termId":"2026-3Q","courseId":"planned","offeringId":"202600005"},
            {"id":"h","termId":"2026-2Q","courseId":"heard","offeringId":"202600008","state":"attending"}
        ])),
        "grades":[{"id":"g","code":"TSE.A203","result":"72"},{"id":"f","code":"TSE.A202","result":"40"}],
        "recommendedCourses":[
            guide("TSE.A201", 200, "required"), guide("TSE.A202", 200, "required"),
            guide("TSE.A203", 200, "required"), guide("TSE.A204", 200, "required"),
            guide("TSE.A205", 200, "required"), guide("TSE.A206", 200, "required"),
            guide("TSE.A207", 200, "recommended"), guide("TSE.A208", 200, ""),
            guide("TSE.A301", 300, "required"), guide("TSE.A101", 100, ""),
        ],
    });
    let catalog = finder_catalog(2026, offerings.to_vec(), &workspace);
    let request = json!({"term":"2026-1Q"});
    let found = required_view(&workspace, &catalog, request.clone());
    // The second year of someone admitted in 2025.
    assert_eq!((found.level, found.levels), (Some(200), vec![200, 300]));
    let read = serde_json::to_value(&found.courses).unwrap();
    let rows: Vec<_> = read
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            let field = |name| row[name].as_str().unwrap_or("-");
            format!(
                "{} {} {} {} {}",
                field("code"),
                field("status"),
                field("picked"),
                row["suggested"],
                // Why the class picked is not picked for the person.
                row["unready"][field("picked")].as_str().unwrap_or("-")
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            "TSE.A201 open 202600002 true -",
            // Failed before, so it is to take again.
            "TSE.A202 open 202600003 true -",
            "TSE.A203 passed - false -",
            "TSE.A204 planned - false -",
            // Without a weekly time it waits for the person's tick.
            "TSE.A205 open 202600006 false untimed",
            "TSE.A206 notOffered - false -",
        ]
    );
    // The rest of the level's table is the person's to choose among: listed
    // with its mark, never added unasked.
    let electives: Vec<_> = found
        .electives
        .iter()
        .map(|course| (course.code.as_str(), course.recommended, course.suggested))
        .collect();
    assert_eq!(electives, [("TSE.A207", true, false), ("TSE.A208", false, false)]);
    // A class sat in on without registering, or a candidate, plans nothing:
    // it adds no credits, and its course is held as it is. Chosen, it counts.
    let elective = |state: &str| {
        let mut workspace = workspace.clone();
        workspace["planItems"][1]["state"] = json!(state);
        let found = required_view(&workspace, &catalog, request.clone());
        let course = found.electives.iter().find(|row| row.code == "TSE.A208");
        let status = serde_json::to_value(course.unwrap().status).unwrap();
        (status, found.elective_planned)
    };
    assert_eq!(elective("attending"), (json!("held"), 0.0));
    assert_eq!(elective("candidate"), (json!("held"), 0.0));
    assert_eq!(elective("planned"), (json!("planned"), 2.0));

    // The other level of the same year lists its own courses.
    let found = required_view(&workspace, &catalog, json!({"term":"2026-1Q","level":300}));
    let picked: Vec<_> = found.courses.iter().map(|c| c.picked.as_deref()).collect();
    assert_eq!(picked, [Some("202600007")]);
    let status = |workspace: &Value, code: &str| {
        let found = required_view(workspace, &catalog, request.clone());
        let course = found
            .courses
            .into_iter()
            .find(|row| row.code == code)
            .unwrap();
        let read = serde_json::to_value(&course).unwrap();
        (
            read["status"].clone(),
            course.suggested,
            read["unready"][course.picked.as_deref().unwrap_or_default()].clone(),
        )
    };
    // A candidate holds its course as it is: neither added again nor chosen.
    let mut held = workspace.clone();
    extend_stored(
        &mut held,
        "courses",
        json!([{"id":"kept","code":"TSE.A201-01","termId":"2026-1Q","offeringId":"202600001"}]),
    );
    extend_stored(
        &mut held,
        "planItems",
        json!([{"id":"k","termId":"2026-1Q","courseId":"kept","offeringId":"202600001","state":"candidate"}]),
    );
    assert_eq!(status(&held, "TSE.A201"), (json!("held"), false, json!(null)));
    // A quarter under way is past registering: none of its classes is
    // picked for the person, and the course says why.
    let mut later = workspace.clone();
    later["currentTerm"] = json!("2026-1Q");
    assert_eq!(status(&later, "TSE.A201"), (json!("open"), false, json!("begun")));

    // A trial its quarter's own syllabus disagrees with is to change, to one
    // of the year's classes: TSE.A201-02 is gone in 2027.
    let mut own = class("202700001", "TSE.A201-01", "1Q", Some((1, [1, 2])));
    own["year"] = 2027.into();
    let next = finder_catalog(2027, vec![own], &workspace);
    let mut trial = workspace.clone();
    extend_stored(
        &mut trial,
        "courses",
        json!([{"id":"trial","code":"TSE.A201-02","termId":"2027-1Q",
            "offeringId":"202600002","meetings":[{"days":[2],"periods":[1,2]}]}]),
    );
    extend_stored(
        &mut trial,
        "planItems",
        json!([{"id":"t","termId":"2027-1Q","courseId":"trial","offeringId":"202600002"}]),
    );
    let found = required_view(&trial, &next, json!({"term":"2027-1Q","level":200}));
    let course = found
        .courses
        .iter()
        .find(|row| row.code == "TSE.A201")
        .unwrap();
    assert_eq!(serde_json::to_value(course.status).unwrap(), json!("needsChange"));
    assert_eq!(course.trial.as_deref(), Some("trial"));
    assert_eq!(ids(&course.classes), ["202700001"]);
}

#[test]
fn the_first_year_lists_its_courses_and_leaves_each_class_to_pick() {
    let offerings = [
        class("202600001", "LAE.E111", "1Q", Some((1, [1, 2]))),
        class("202600002", "LAS.M101-01", "2Q", Some((2, [1, 2]))),
        class("202600003", "LAS.M101-02", "2Q", Some((3, [1, 2]))),
        class("202600004", "LAH.H101", "4Q", Some((1, [5, 6]))),
        class("202600005", "LAH.H102", "3Q", Some((1, [5, 6]))),
        class("202600006", "LAH.S101", "3Q", Some((1, [5, 6]))),
        class("202600007", "LAH.S102", "2Q", Some((1, [5, 6]))),
    ];
    let workspace = json!({
        "currentTerm":"2025-4Q",
        "academicProfile":{"admissionYear":2026},
        "settings":{"departmentId":"transdisciplinary"},
        "courses":[], "memberships":[], "planItems":[], "recommendedCourses":[],
        "grades":[{"id":"g","code":"LAH.H101","result":"80"}],
    });
    let catalog = finder_catalog(2026, offerings.to_vec(), &workspace);
    let list = |workspace: &Value, catalog: &FinderCatalog, request: Value| {
        serde_json::to_value(required_view(workspace, catalog, request)).unwrap()
    };
    let shown = |courses: &Value| -> Vec<String> {
        let courses = courses.as_array().unwrap().iter();
        courses
            .filter(|course| course["status"] != "notOffered")
            .map(|course| {
                let field = |name: &str| course[name].as_str().unwrap_or("-").to_owned();
                let (code, picked, status) = (field("code"), field("picked"), field("status"));
                format!("{code} {picked} {status} {}", course["credits"])
            })
            .collect()
    };
    let read = list(&workspace, &catalog, json!({"term":"2026-1Q"}));
    // The first year of someone admitted in 2026 is the first year's list,
    // of their own year's study guide.
    assert_eq!(read["department"], "first-year");
    assert_eq!(read["departments"][0]["id"], "first-year");
    assert_eq!(read["levels"], json!([]));
    assert_eq!(read["firstYear"], json!({"year":2026,"basis":"own"}));
    // By quarter, nothing ticked, with the guide's credits, and a class
    // picked only where there is one: which of several is the person's,
    // the guide does not say.
    assert!(read["courses"]
        .as_array()
        .unwrap()
        .iter()
        .all(|course| course["suggested"] == false));
    assert_eq!(shown(&read["courses"]), ["LAE.E111 202600001 open 1.0", "LAS.M101 - open 2.0"]);
    let groups = |read: &Value| -> Vec<(Value, Vec<String>)> {
        let groups = read["groups"].as_array().unwrap().iter();
        groups
            .map(|group| (group["kind"].clone(), shown(&group["courses"])))
            .collect()
    };
    assert_eq!(
        groups(&read),
        [
            // A course passed meets its group: the rest are not listed.
            (json!("humanities"), vec!["LAH.H101 202600004 passed 1.0".to_owned()]),
            (
                json!("socialSciences"),
                vec![
                    "LAH.S102 202600007 open 1.0".to_owned(),
                    "LAH.S101 202600006 open 1.0".to_owned()
                ]
            ),
            (json!("interdisciplinary"), vec![]),
        ]
    );

    // A course registered in a quarter that is over, with no grade for it
    // yet, awaits it: it is neither open again nor planned anew, and meets
    // its group. Failed there, it is open again; taken again, it awaits the
    // new quarter's grade.
    let mut taken = workspace.clone();
    taken["currentTerm"] = "2026-4Q".into();
    taken["courses"] = stored(
        "courses",
        json!([
            {"id":"e","code":"LAE.E111","termId":"2026-1Q","offeringId":"202600001"},
            {"id":"s","code":"LAH.S101","termId":"2026-3Q","offeringId":"202600006"},
        ]),
    );
    taken["memberships"] = stored(
        "memberships",
        json!([
            {"id":"me","termId":"2026-1Q","courseId":"e"},
            {"id":"ms","termId":"2026-3Q","courseId":"s"},
        ]),
    );
    let request = json!({"term":"2027-1Q","department":"first-year"});
    let english = |taken: &Value| {
        let read = list(taken, &catalog, request.clone());
        let mut courses = read["courses"].as_array().unwrap().clone().into_iter();
        let english = courses.find(|course| course["code"] == "LAE.E111").unwrap();
        let shown = shown(&json!([english]))[0].clone();
        (shown, english["terms"].clone(), groups(&read))
    };
    let (shown, terms, groups_read) = english(&taken);
    assert_eq!(shown, "LAE.E111 202600001 awaiting 1.0");
    assert_eq!(terms, json!(["2026-1Q"]));
    assert_eq!(groups_read[1].1, ["LAH.S101 202600006 awaiting 1.0"]);
    let failed = json!({"id":"f","code":"LAE.E111","result":"不可",
        "completed":"2026前学期","quarter":"1"});
    taken["grades"].as_array_mut().unwrap().push(failed);
    assert_eq!(english(&taken).0, "LAE.E111 202600001 open 1.0");
    extend_stored(
        &mut taken,
        "courses",
        json!([{"id":"again","code":"LAE.E111","termId":"2026-3Q","offeringId":"202600001"}]),
    );
    extend_stored(
        &mut taken,
        "memberships",
        json!([{"id":"ma","termId":"2026-3Q","courseId":"again"}]),
    );
    let (shown, terms, _) = english(&taken);
    assert_eq!(shown, "LAE.E111 202600001 awaiting 1.0");
    assert_eq!(terms, json!(["2026-3Q"]));

    // A trial whose class is gone from its year's syllabus does not meet
    // its group: the others stay listed to take in its place.
    let mut trial = workspace.clone();
    trial["courses"] = stored(
        "courses",
        json!([{"id":"trial","code":"LAH.S101","termId":"2027-3Q",
            "offeringId":"202600006","meetings":[{"days":[1],"periods":[5,6]}]}]),
    );
    trial["planItems"] = stored(
        "planItems",
        json!([{"id":"t","termId":"2027-3Q","courseId":"trial","offeringId":"202600006"}]),
    );
    let mut next = class("202700001", "LAH.S102", "2Q", Some((1, [5, 6])));
    let mut later = class("202700002", "LAH.S103", "3Q", Some((2, [5, 6])));
    for row in [&mut next, &mut later] {
        row["year"] = 2027.into();
    }
    let catalog = finder_catalog(2027, vec![next, later], &trial);
    let read = list(&trial, &catalog, json!({"term":"2027-1Q","department":"first-year"}));
    assert_eq!(
        groups(&read)[1].1,
        [
            "LAH.S101 - needsChange 1.0",
            "LAH.S102 202700001 open 1.0",
            "LAH.S103 202700002 open 1.0"
        ]
    );
    assert_eq!(read["groups"][1]["courses"][0]["trial"], "trial");

    // Without an admission year the latest guide is shown as a reference;
    // with one the table lacks, the list says it has none for that year.
    let mut unknown = workspace.clone();
    unknown["academicProfile"] = json!({});
    let request = json!({"term":"2026-1Q","department":"first-year"});
    let read = list(&unknown, &catalog, request.clone());
    assert_eq!(read["firstYear"], json!({"year":2026,"basis":"reference"}));
    let mut other = workspace.clone();
    other["academicProfile"]["admissionYear"] = 2025.into();
    let read = list(&other, &catalog, request);
    assert_eq!(read["firstYear"], json!({"year":2025,"basis":"missing"}));
    assert_eq!(read["courses"], json!([]));
    assert_eq!(read["groups"], json!([]));
}

/// A plan row the planner cannot read is named with its problem, and the
/// rest of the year reads on: a quarter that is no quarter used to fail the
/// year's moves whole.
#[test]
fn an_unreadable_plan_row_is_named_and_the_rest_reads_on() {
    let offerings = [
        class("202600001", "TSE.A201-01", "1Q", Some((1, [1, 2]))),
        class("202600002", "TSE.A201-02", "1Q", Some((2, [1, 2]))),
    ];
    let workspace = json!({
        "currentTerm":"2026-1Q",
        "courses":[{"id":"a","code":"TSE.A201-01","termId":"2026-1Q","offeringId":"202600001"}],
        "memberships":[],
        "planItems":[
            {"id":"good","termId":"2026-1Q","courseId":"a","offeringId":"202600001"},
            {"id":"no-course","termId":"2026-1Q","courseId":"","offeringId":"202600002"},
            {"id":"bad-term","termId":"2026-5Q","courseId":"a","offeringId":"202600001"},
            {"id":"bad-offering","termId":"2026-1Q","courseId":"a","offeringId":"2026-01"}
        ],
    });
    let catalog = finder_catalog(2026, offerings.to_vec(), &workspace);
    let personal = FinderPersonal::new(&workspace, &catalog, "2026-1Q").unwrap();
    let request: YearPlanRequest = serde_json::from_value(json!({"term":"2026-1Q"})).unwrap();
    let plan = year_plan(&workspace, &catalog, &request).unwrap();
    assert_eq!(
        serde_json::to_value(&plan.unreadable).unwrap(),
        json!([
            {"id":"no-course","problem":"noCourse"},
            {"id":"bad-term","problem":"badTerm"},
            {"id":"bad-offering","problem":"badOffering"}
        ])
    );
    let choices = year_choices(&workspace, &catalog, &personal, &request).unwrap();
    assert_eq!(ids(&choices.moves["a"].classes), ["202600002"]);
}

#[test]
fn a_clash_lists_its_ways_out_and_says_when_no_class_helps() {
    let offerings = [
        class("202600001", "TSE.A201-01", "1Q", Some((1, [1, 2]))),
        class("202600002", "TSE.A201-02", "1Q", Some((2, [1, 2]))),
        class("202600003", "TSE.A202", "1Q", Some((1, [1, 2]))),
        class("202600004", "TSE.A203", "2Q", Some((3, [1, 2]))),
        class("202600005", "TSE.A204", "2Q", Some((3, [1, 2]))),
    ];
    let planned = ["202600001", "202600003", "202600004", "202600005"];
    let (store, cache) = planned_year("clash-groups", &offerings, &planned);
    let request = serde_json::from_value(json!({"term":"2026-2Q"})).unwrap();
    let found = cache.year_choices(&store, request).unwrap();
    let groups = serde_json::to_value(&found.groups).unwrap();
    // The quarter on screen comes first.
    let term = |index: usize| groups[index]["slots"][0]["termId"].as_str().unwrap();
    assert_eq!((found.groups.len(), term(0), term(1)), (2, "2026-2Q", "2026-1Q"));
    assert_eq!(groups[0]["inseparable"].as_array().unwrap().len(), 1);
    assert_eq!(groups[1]["inseparable"], json!([]));
    let member = groups[1]["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|member| member["offeringId"] == "202600001")
        .unwrap();
    assert_eq!(member["draftTerm"], "2026-1Q");
    // Its other classes are the year's moves for it, as the course panel's.
    let moves = serde_json::to_value(&found.moves).unwrap();
    let classes = moves[member["courseId"].as_str().unwrap()]["classes"]
        .as_array()
        .unwrap();
    assert_eq!(classes.len(), 1);
    assert_eq!(classes[0]["course"]["id"], "202600002");
    assert_eq!(classes[0]["clashes"], json!([]));

    // Every draft of the year can move to another year, clash or not, and
    // says what it would meet there: TSE.A202 is planned in 2027 on the same
    // Monday.
    use crate::workspace::{tests::mutate, WorkspaceIntent, WorkspaceService};
    let service = WorkspaceService::new(store.clone());
    let today = service.read_back().unwrap().workspace["currentTerm"]
        .as_str()
        .unwrap()
        .to_owned();
    mutate(&service, add_rows("2027-1Q", &offerings[2..3]));
    let request = || serde_json::from_value(json!({"term":"2026-1Q"})).unwrap();
    let plan = cache.year_plan(&store, request()).unwrap();
    // A search adds to any of these years; the moves below go to the others.
    assert!(plan.years.contains(&2026) && plan.years.contains(&2027));
    let moves = cache.year_choices(&store, request()).unwrap().moves;
    // The course panel changes class from the same read as the clash list.
    let draft = moves.values().find(|row| row.offering_id == "202600001");
    let classes: Vec<_> = draft
        .unwrap()
        .classes
        .iter()
        .map(|row| text(&row.course, "id"))
        .collect();
    assert_eq!(classes, ["202600002"]);
    let mut moving: Vec<_> = moves
        .values()
        .flat_map(|row| {
            row.targets.iter().map(|target| {
                let clashes = target.clashes.as_ref().unwrap();
                let titles: Vec<_> = clashes
                    .iter()
                    .map(|clash| format!("{} {}", clash.term_id.as_deref().unwrap(), clash.title))
                    .collect();
                format!(
                    "{} {}→{} {}",
                    row.offering_id,
                    row.draft_term,
                    target.term_id,
                    titles.join(",")
                )
            })
        })
        .collect();
    moving.sort();
    let title = offerings[2]["title"]["en"].as_str().unwrap();
    // Each draft can go to its quarter of every other year of study, here up
    // to two past its own when the admission year is unknown, none that is
    // over by today, and none that `move_refusal` refuses.
    let target = |line: &String| line.split(['→', ' ']).nth(2).unwrap().to_owned();
    assert_eq!(
        moving,
        [
            // Monday 1–2 in 2027-1Q holds TSE.A202.
            format!("202600001 2026-1Q→2027-1Q 2027-1Q {title}"),
            "202600001 2026-1Q→2028-1Q ".to_owned(),
            // 202600003 is planned in 2027-1Q already, so `move_refusal`
            // refuses moving it to 2027 or 2028.
            "202600004 2026-2Q→2027-2Q ".to_owned(),
            "202600004 2026-2Q→2028-2Q ".to_owned(),
            "202600005 2026-2Q→2027-2Q ".to_owned(),
            "202600005 2026-2Q→2028-2Q ".to_owned(),
        ]
        .into_iter()
        .filter(|line| target(line) >= today)
        .collect::<Vec<_>>()
    );
    // A listed destination really goes through the edit, and a candidate
    // whose subject has another class chosen in a later year lists neither
    // that year nor any other class or year `move_refusal` refuses.
    let course_of = |offering: &str, term: &str| {
        let workspace = service.read_back().unwrap().workspace;
        let plans = workspace["planItems"].as_array().unwrap().clone();
        let plan = plans.iter().find(|row| {
            row["offeringId"] == offering && row["termId"] == term && row["deletedAt"].is_null()
        });
        plan.unwrap()["courseId"].as_str().unwrap().to_owned()
    };
    let listed = moves
        .values()
        .find(|row| row.offering_id == "202600004")
        .unwrap();
    let to = listed.targets[0].term_id.clone();
    mutate(
        &service,
        WorkspaceIntent::EditPlan {
            edit: crate::workspace::PlanEdit::Replace {
                course_id: course_of("202600004", "2026-2Q"),
                term_id: listed.draft_term.clone(),
                offering_id: listed.offering_id.clone(),
                to_term_id: to,
            },
        },
    );
    mutate(&service, WorkspaceIntent::UndoPlanEdit { step: None });
    mutate(
        &service,
        WorkspaceIntent::EditPlan {
            edit: crate::workspace::PlanEdit::Mark {
                course_id: course_of("202600001", "2026-1Q"),
                term_id: "2026-1Q".into(),
                state: PlanState::Candidate,
                sets_aside: None,
            },
        },
    );
    mutate(&service, add_rows("2027-1Q", &offerings[1..2]));
    let refused_moves = cache.year_choices(&store, request()).unwrap().moves;
    let candidate_move = refused_moves
        .values()
        .find(|row| row.offering_id == "202600001")
        .unwrap();
    assert!(candidate_move.targets.is_empty(), "{:?}", candidate_move.targets);
    assert!(candidate_move.classes.is_empty(), "{:?}", candidate_move.classes);
    // Restore the workspace for the candidate-clash check below.
    mutate(&service, WorkspaceIntent::UndoPlanEdit { step: None });
    mutate(&service, WorkspaceIntent::UndoPlanEdit { step: None });

    // A candidate stays on the timetable without being chosen: it makes no
    // clash and adds no credits, and a search names it as a candidate. A
    // class change keeps it one.
    let second = || serde_json::from_value(json!({"term":"2026-2Q"})).unwrap();
    let before = cache.year_plan(&store, second()).unwrap().quarters[1].clone();
    assert_eq!((before.candidates, before.candidate_credits), (0, 0.0));
    let course_of = |offering: &str| {
        let workspace = service.read_back().unwrap().workspace;
        let plans = workspace["planItems"].as_array().unwrap().clone();
        let plan = plans
            .iter()
            .find(|row| row["offeringId"] == offering && row["deletedAt"].is_null());
        plan.unwrap()["courseId"].as_str().unwrap().to_owned()
    };
    let mark = |state| WorkspaceIntent::EditPlan {
        edit: crate::workspace::PlanEdit::Mark {
            course_id: course_of("202600005"),
            term_id: "2026-2Q".into(),
            state,
            sets_aside: None,
        },
    };
    mutate(&service, mark(PlanState::Candidate));
    let plan = cache.year_plan(&store, second()).unwrap();
    let after = &plan.quarters[1];
    let groups = || cache.year_choices(&store, second()).unwrap().groups;
    assert_eq!(groups().len(), 1, "only the 1Q clash is left");
    assert_eq!(after.candidates, 1);
    assert!(after.candidate_credits > 0.0);
    assert_eq!(after.credits + after.candidate_credits, before.credits);
    let search = json!({"year":2026,"term":"2026-2Q","keys":["TSE.A203"]});
    let row = cache
        .query(&store, serde_json::from_value(search).unwrap())
        .unwrap();
    let clashes: Vec<_> = row.rows[0]
        .clashes
        .iter()
        .map(|clash| clash.candidate)
        .collect();
    assert_eq!(clashes, [true]);
    mutate(&service, mark(PlanState::Planned));
    assert_eq!(groups().len(), 2);
}

/// A draft planned from last year's syllabus is a trial while its quarter's
/// own is not out. Once it is, each trial is checked against it: the same
/// subject in the same quarter at the same times matches, the same class
/// elsewhere has changed, and a class the year dropped still lists the
/// subject's others (the plan's own code finds them once the catalog no
/// longer has the old class). The matches become the year's classes in one
/// step Undo takes back, keeping their state and note.
#[test]
fn a_trial_draft_is_checked_against_its_quarters_own_syllabus_and_adopted() {
    use crate::workspace::{
        tests::mutate, AdoptedDraft, PlanEdit, WorkspaceIntent, WorkspaceService,
    };
    let last_year = [
        class("202600001", "TSE.A201", "1Q", Some((1, [1, 2]))),
        class("202600002", "TSE.A202", "1Q", Some((2, [3, 4]))),
        class("202600003", "TSE.A203-01", "1Q", Some((3, [1, 2]))),
        class("202600004", "TSE.A204", "1Q", Some((4, [1, 2]))),
        class("202600005", "TSE.A205", "3Q", Some((1, [5, 6]))),
        class("202600006", "TSE.A206-01", "1Q", Some((5, [1, 2]))),
        class("202600007", "TSE.A207", "1Q", Some((3, [5, 6]))),
    ];
    let store = app_local::test_support::data("trial-drafts");
    store.catalog_upsert_offerings(&last_year).unwrap();
    let service = WorkspaceService::new(store.clone());
    let cache = FinderCache::default();
    let edit = |edit| WorkspaceIntent::EditPlan { edit };
    mutate(&service, add_rows("2027-1Q", &last_year));
    // The course each offering is planned as, and its draft's state.
    let planned = |offering: &str| {
        let workspace = service.read_back().unwrap().workspace;
        let plan = workspace["planItems"]
            .as_array()
            .unwrap()
            .iter()
            .find(|plan| plan["deletedAt"].is_null() && plan["offeringId"] == offering)
            .cloned();
        plan.map(|plan| (text(&plan, "courseId").to_owned(), PlanState::of(&plan)))
    };
    let course = |offering: &str| planned(offering).unwrap().0;
    let request = || serde_json::from_value(json!({"term":"2027-1Q"})).unwrap();
    // Each trial as "offering kind class", by the offering it was planned from.
    let checks = || -> Vec<String> {
        let trials = cache.year_plan(&store, request()).unwrap().trials;
        let mut found: Vec<_> = last_year
            .iter()
            .filter_map(|row| {
                let trial = trials.get(&planned(text(row, "id"))?.0)?;
                assert_eq!(trial.source_year, 2026);
                let trial = serde_json::to_value(trial).unwrap();
                let class = trial["check"]["class"]["id"].as_str().unwrap_or("-");
                let kind = trial["check"]["kind"].as_str().unwrap();
                Some(format!("{} {kind} {class}", text(row, "id")))
            })
            .collect();
        found.sort();
        found
    };
    assert_eq!(
        checks(),
        [
            "202600001 unpublished -",
            "202600002 unpublished -",
            "202600003 unpublished -",
            "202600004 unpublished -",
            "202600005 unpublished -",
            "202600006 unpublished -",
            "202600007 unpublished -",
        ]
    );

    let own = |id: &str, code: &str, slot: (u8, [u8; 2])| {
        let mut row = class(id, code, "1Q", Some(slot));
        row["year"] = 2027.into();
        row
    };
    store
        .catalog_upsert_offerings(&[
            own("202700001", "TSE.A201", (1, [1, 2])),
            own("202700002", "TSE.A202", (5, [5, 6])),
            own("202700003", "TSE.A203-02", (3, [3, 4])),
            // The two classes of TSE.A206 swap times: the draft's own
            // class has moved, and the other one at its old time is not it.
            own("202700004", "TSE.A206-01", (5, [3, 4])),
            own("202700005", "TSE.A206-02", (5, [1, 2])),
            // Two classes share TSE.A207's code: neither is taken for it.
            own("202700006", "TSE.A207", (3, [5, 6])),
            own("202700007", "TSE.A207", (4, [5, 6])),
        ])
        .unwrap();
    assert_eq!(
        checks(),
        [
            "202600001 matches 202700001",
            "202600002 changed 202700002",
            "202600003 classGone -",
            "202600004 notOffered -",
            "202600005 unpublished -",
            "202600006 changed 202700004",
            "202600007 unclear -",
        ]
    );
    let choices = cache.year_choices(&store, request()).unwrap();
    let moves = serde_json::to_value(&choices.moves).unwrap();
    let classes = &moves[course("202600003")]["classes"];
    assert_eq!(classes.as_array().map(Vec::len), Some(1));
    assert_eq!(classes[0]["course"]["id"], "202700003");
    // Gone from its year's own syllabus, it is still held to `move_refusal`:
    // with another class of its subject chosen in a later year it stays put.
    let gone_moves = || {
        let choices = cache.year_choices(&store, request()).unwrap();
        choices.moves[&course("202600003")].targets.len()
    };
    assert!(gone_moves() > 0);
    mutate(
        &service,
        edit(PlanEdit::Mark {
            course_id: course("202600003"),
            term_id: "2027-1Q".into(),
            state: PlanState::Candidate,
            sets_aside: None,
        }),
    );
    mutate(&service, add_rows("2028-1Q", &[own("202700003", "TSE.A203-02", (3, [3, 4]))]));
    assert_eq!(gone_moves(), 0);
    mutate(&service, WorkspaceIntent::UndoPlanEdit { step: None });
    mutate(&service, WorkspaceIntent::UndoPlanEdit { step: None });

    let matched = course("202600001");
    mutate(
        &service,
        edit(PlanEdit::Mark {
            course_id: matched.clone(),
            term_id: "2027-1Q".into(),
            state: PlanState::Candidate,
            sets_aside: None,
        }),
    );
    mutate(
        &service,
        WorkspaceIntent::SetTimetableNote {
            course_id: matched.clone(),
            note: "ask first".into(),
        },
    );
    let adopt = |drafts: &[(String, &str)]| {
        edit(PlanEdit::Adopt {
            term_id: "2027-1Q".into(),
            drafts: drafts
                .iter()
                .map(|(course_id, offering_id)| AdoptedDraft {
                    course_id: course_id.clone(),
                    offering_id: (*offering_id).into(),
                })
                .collect(),
        })
    };
    // Its class planned beside it already, as a draft of its own, is no
    // class to adopt: the two would be one draft, and the chosen class would
    // become a candidate as the trial is. The trial says so and is left as
    // it is, until the person removes one of them.
    mutate(&service, crate::workspace::tests::add_ids("2027-1Q", &["202700001"]));
    let chosen = PlanEdit::Mark {
        course_id: course("202700001"),
        term_id: "2027-1Q".into(),
        state: PlanState::Planned,
        sets_aside: None,
    };
    mutate(&service, edit(chosen));
    assert_eq!(checks()[0], "202600001 planned 202700001");
    mutate(&service, adopt(&[(matched.clone(), "202700001")]));
    assert_eq!(planned("202600001").unwrap().1, PlanState::Candidate);
    assert_eq!(planned("202700001").unwrap().1, PlanState::Planned);
    let removed = PlanEdit::Remove {
        course_ids: vec![course("202700001")],
        term_id: "2027-1Q".into(),
    };
    mutate(&service, edit(removed));
    assert_eq!(checks()[0], "202600001 matches 202700001");

    // Adopting checks each draft again: one whose class no longer matches,
    // or another year's class, is left for the person, and the rest goes on.
    let adopted = mutate(
        &service,
        adopt(&[
            (course("202600002"), "202700002"),
            (course("202600004"), "202600005"),
            (matched, "202700001"),
        ]),
    );
    assert!(planned("202600002").is_some() && planned("202600004").is_some());
    assert!(planned("202600001").is_none());
    let (class, state) = planned("202700001").unwrap();
    assert_eq!(state, PlanState::Candidate);
    let note = adopted.workspace["courses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == class.as_str())
        .map(|row| row["overrides"]["note"].clone());
    assert_eq!(note, Some(json!("ask first")));
    assert_eq!(checks().len(), 6);

    let step = service.plan_history().undo;
    mutate(&service, WorkspaceIntent::UndoPlanEdit { step });
    assert!(planned("202700001").is_none());
    assert_eq!(planned("202600001").unwrap().1, PlanState::Candidate);
    assert_eq!(checks()[0], "202600001 matches 202700001");
}

// The view a search reads carries only what its changes feed; without the
// study guide in it the finder has no marks and no required courses.
#[test]
fn the_stored_study_guide_reaches_the_finder() {
    let (store, cache) = planned_year("stored-guide", &[], &[]);
    let departments = serde_json::from_str(include_str!(
        "../../tests/fixtures/subscriptions/data/2025/departments.json"
    ))
    .unwrap();
    store
        .write(None, |tx| subscriptions::apply_reference(tx, None, Some(&departments)))
        .unwrap();
    let request = json!({"term":"2026-1Q","department":"cs","level":300});
    let found = cache
        .required(&store, serde_json::from_value(request).unwrap())
        .unwrap();
    let codes: Vec<_> = found.courses.iter().map(|row| row.code.as_str()).collect();
    assert_eq!(codes, ["CSC.Z380", "CSC.Z381", "CSC.Z388", "CSC.Z399"]);
}

/// A class of the year, once planned, follows its syllabus: new times and
/// credits show at once, and a class the school moves to other quarters or
/// drops is marked for the person to change, then moves whole.
#[test]
fn a_planned_class_of_the_year_follows_its_syllabus() {
    use crate::workspace::{tests::mutate, PlanEdit, WorkspaceIntent, WorkspaceService};
    let mut first = class("202700001", "TSE.A201", "1Q", Some((1, [1, 2])));
    first["year"] = 2027.into();
    let store = app_local::test_support::data("class-follows-syllabus");
    let cache = FinderCache::default();
    // Other classes of the year say its 1Q and 2Q syllabus is out.
    let others: Vec<_> = [("202700008", "1Q"), ("202700009", "2Q")]
        .into_iter()
        .map(|(id, quarter)| {
            let mut row = class(id, "TSE.A299", quarter, Some((5, [7, 8])));
            row["year"] = 2027.into();
            row
        })
        .collect();
    store.catalog_upsert_offerings(&others).unwrap();
    store
        .catalog_upsert_offerings(std::slice::from_ref(&first))
        .unwrap();
    plan(&store, "2027-1Q", vec![first.clone()]);
    let service = WorkspaceService::new(store.clone());
    let request = || serde_json::from_value(json!({"term":"2027-1Q"})).unwrap();
    // The course as the timetable shows it, its plans and the year's checks.
    let read = || {
        let workspace = service.read_back().unwrap().workspace;
        let course = workspace["courses"]
            .as_array()
            .unwrap()
            .iter()
            .find(|course| course["offeringId"] == "202700001")
            .cloned()
            .unwrap();
        let plans: Vec<_> = workspace["planItems"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|plan| plan["deletedAt"].is_null())
            .map(|plan| text(plan, "termId").to_owned())
            .collect();
        let year = cache.year_plan(&store, request()).unwrap();
        let checks = serde_json::to_value(&year.trials).unwrap();
        (course, plans, year.quarters[0].credits, checks)
    };
    let mut changed = first.clone();
    changed["schedule"] = json!([{"kind":"weekly","day":3,"periods":[5,6]}]);
    changed["credits"] = json!({"lecture":1,"exercise":0,"lab":0});
    store
        .catalog_upsert_offerings(std::slice::from_ref(&changed))
        .unwrap();
    let (course, plans, credits, checks) = read();
    assert_eq!(
        (&course["meetings"][0]["days"], &course["meetings"][0]["periods"]),
        (&json!([3]), &json!([5, 6]))
    );
    assert_eq!((plans, credits, checks), (vec!["2027-1Q".into()], 1.0, json!({})));

    let mut moved = changed.clone();
    moved["quarters"] = json!(["2Q"]);
    store
        .catalog_upsert_offerings(std::slice::from_ref(&moved))
        .unwrap();
    let (course, _, _, checks) = read();
    let course_id = text(&course, "id").to_owned();
    let check = &checks[&course_id];
    assert_eq!(
        (
            &check["check"]["kind"],
            &check["check"]["class"]["id"],
            &check["fromEarlierYear"],
            &check["needsChange"]
        ),
        (&json!("changed"), &json!("202700001"), &json!(false), &json!(true))
    );
    // The person takes it to its new quarter as a class change.
    mutate(
        &service,
        WorkspaceIntent::EditPlan {
            edit: PlanEdit::Replace {
                course_id: course_id.clone(),
                term_id: "2027-1Q".into(),
                offering_id: "202700001".into(),
                to_term_id: "2027-1Q".into(),
            },
        },
    );
    let (_, plans, _, checks) = read();
    assert_eq!((plans, checks), (vec!["2027-2Q".into()], json!({})));

    // A class the school drops is marked too, its plan left as it was.
    store
        .catalog_write(2027, |tx| {
            tx.execute(
                "UPDATE offerings SET missing_since = '2027-04-01' WHERE id = '202700001'",
                [],
            )
            .map_err(app_local::store::DataError::from)
        })
        .unwrap();
    let (_, plans, _, checks) = read();
    assert_eq!(plans, ["2027-2Q"]);
    assert_eq!(checks[&course_id]["check"]["kind"], "notOffered");
}
