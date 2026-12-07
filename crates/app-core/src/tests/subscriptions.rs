use super::*;
use crate::data::{commit_on, migrations};
use crate::subscriptions::feeds::RecommendationMark;
use rusqlite::Connection;
use serde_json::{json, Value};

/// One file of Isct-Data as it publishes it, by its path in that
/// repository (`subjects/v1/subjects.json`). The files are not in this
/// repository: `ISCT_DATA_DIR` names a folder laid out like Isct-Data, the
/// pinned files the `isct-data` workflow fetches, so the tests that read it
/// carry `isct_data` in their names and run only with `--ignored`.
pub(crate) fn isct_data(path: &str) -> String {
    let root = std::env::var("ISCT_DATA_DIR").unwrap_or_else(|_| {
        panic!("ISCT_DATA_DIR must name a folder laid out like Isct-Data, holding {path}")
    });
    std::fs::read_to_string(std::path::Path::new(&root).join(path))
        .unwrap_or_else(|error| panic!("cannot read {path} in ISCT_DATA_DIR ({root}): {error}"))
}

fn source() -> Value {
    json!([{
        "id": "official",
        "title": "Official notice",
        "url": "https://example.com/exam.pdf"
    }])
}

#[test]
fn exam_and_exam_week_class_feeds_validate_and_store_apart() {
    let feed_json = |kind: &str, timing: Value| {
        let mut entry = json!({
            "id": "row-one",
            "kind": kind,
            "status": "scheduled",
            "quarter": "2Q",
            "courseCode": "CSC.T241",
            "date": "2026-07-29",
            "room": {"ja": "W9-101"},
            "label": {"ja": "試験"},
            "sourceIds": ["official"],
            "sourcePages": [1]
        });
        entry
            .as_object_mut()
            .unwrap()
            .extend(timing.as_object().unwrap().clone());
        json!({
            "schemaVersion": 1,
            "academicYear": 2026,
            "timezone": "Asia/Tokyo",
            "source": source(),
            "entries": [entry]
        })
        .to_string()
    };
    let periods = json!({"periods": [3, 4]});
    let exact = json!({"startTime": "10:45", "endTime": "12:25"});
    let exams = ExamFeedKind::Exams;
    let classes = ExamFeedKind::ExamWeekClasses;
    // Each dataset accepts only its own row kind; a class row needs periods.
    assert!(validate_exam_feed(&feed_json("class", periods.clone()), 2026, "2q", exams).is_err());
    assert!(validate_exam_feed(&feed_json("exam", periods.clone()), 2026, "2q", classes).is_err());
    assert!(validate_exam_feed(&feed_json("class", exact.clone()), 2026, "2q", classes).is_err());
    assert!(validate_exam_feed(&feed_json("exam", exact), 2026, "2q", exams).is_ok());

    let published = |kind, raw: String| PublishedExamFeed {
        kind,
        level: "undergraduate".into(),
        quarter: "2q".into(),
        url: "https://example.com/feed.json".into(),
        feed: validate_exam_feed(&raw, 2026, "2q", kind).unwrap(),
    };
    let exam = published(exams, feed_json("exam", periods.clone()));
    let class = published(classes, feed_json("class", periods));
    let mut connection = migrations::open_in_memory().unwrap();
    assert_eq!(
        commit_on(&mut connection, |tx| apply_exam_feed(tx, &exam))
            .map(|(changed, _)| changed)
            .unwrap(),
        1
    );
    assert_eq!(
        commit_on(&mut connection, |tx| apply_exam_feed(tx, &class))
            .map(|(changed, _)| changed)
            .unwrap(),
        1
    );
    // Re-applying one dataset must not mark the other's rows missing, even
    // when both use the same entry id.
    commit_on(&mut connection, |tx| apply_exam_feed(tx, &exam))
        .map(|(changed, _)| changed)
        .unwrap();
    let rows: Vec<Value> = connection
        .prepare("SELECT value FROM exams WHERE missing_since IS NULL ORDER BY id")
        .unwrap()
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .map(|raw| serde_json::from_str(&raw.unwrap()).unwrap())
        .collect();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["quarter"], "2Q");
    assert_eq!(
        rows.iter()
            .map(|row| (
                row["kind"].as_str().unwrap(),
                row["sourceKey"].as_str().unwrap()
            ))
            .collect::<Vec<_>>(),
        [
            (
                "class",
                "reference:exam-week-classes:2026:undergraduate:2q:row-one"
            ),
            ("exam", "reference:exams:2026:undergraduate:2q:row-one"),
        ]
    );
}

#[test]
fn validates_important_date_ranges_and_sources() {
    let entry = json!({
        "id": "festival",
        "startDate": "2026-11-01",
        "endDate": "2026-11-02",
        "label": {"ja": "工大祭"},
        "category": "campus-festival",
        "sourceIds": ["official"]
    });
    let feed = |entries: Value| {
        json!({
            "schemaVersion": 1,
            "academicYear": 2026,
            "timezone": "Asia/Tokyo",
            "source": source(),
            "entries": entries
        })
        .to_string()
    };
    let value = validate_important_dates(&feed(json!([entry])), 2026).unwrap();
    assert_eq!(value.entries.len(), 1);
    assert!(validate_important_dates(&feed(json!([entry])), 2025).is_err());

    let with = |field: &str, replacement: Value| {
        let mut changed = entry.clone();
        changed[field] = replacement;
        feed(json!([changed]))
    };
    for (case, raw) in [
        ("reversed range", with("startDate", json!("2026-11-03"))),
        (
            "outside the academic year",
            with("endDate", json!("2027-04-01")),
        ),
        ("unknown source", with("sourceIds", json!(["unlisted"]))),
        ("no source", with("sourceIds", json!([]))),
        ("unknown category", with("category", json!("holiday"))),
        ("blank label", with("label", json!({"ja": " "}))),
        ("duplicate id", feed(json!([entry, entry]))),
    ] {
        assert!(validate_important_dates(&raw, 2026).is_err(), "{case}");
    }
}

fn fixture_selection(
    academic_year: i32,
    admission_year: i32,
) -> Result<(AcademicCalendar, Departments), SubscriptionError> {
    if academic_year != 2026 {
        return Err(format!("no fixture academic calendar for {academic_year}").into());
    }
    let calendar = validate_academic_calendar(&isct_data("academic-calendar/2026.json"))?;
    let departments = match admission_year {
        2025 => validate_departments(&isct_data("departments-v2/2025.json"))?,
        2026 => validate_departments(&isct_data("departments-v2/2026.json"))?,
        _ => return Err(format!("no fixture guide for admission year {admission_year}").into()),
    };
    Ok((calendar, departments))
}

#[test]
#[ignore = "needs Isct-Data in ISCT_DATA_DIR"]
fn isct_data_calendar_validation_rejects_missing_fields_bad_dates_and_unknown_types() {
    validate_academic_calendar(include_str!(
        "../../tests/fixtures/subscriptions/academic-calendar-v1.json"
    ))
    .expect("v1 subscriptions still import");
    let official: Value =
        serde_json::from_str(&isct_data("academic-calendar/2026.json")).expect("fixture JSON");

    let mut missing = official.clone();
    missing.as_object_mut().unwrap().remove("quarters");
    assert!(validate_academic_calendar(&missing.to_string()).is_err());

    let mut bad_date = official.clone();
    bad_date["quarters"]["1Q"]["start"] = Value::String("2026-13-40".into());
    assert!(validate_academic_calendar(&bad_date.to_string()).is_err());

    let mut unknown_type = official;
    unknown_type["days"][0]["type"] = Value::String("unexpected-closure".into());
    assert!(validate_academic_calendar(&unknown_type.to_string()).is_err());
}

#[test]
#[ignore = "needs Isct-Data in ISCT_DATA_DIR"]
fn isct_data_department_validation_rejects_a_missing_required_field() {
    let mut official: Value =
        serde_json::from_str(&isct_data("departments-v2/2026.json")).expect("fixture JSON");
    official["departments"][0]
        .as_object_mut()
        .unwrap()
        .remove("syllabusScope");
    assert!(validate_departments(&official.to_string()).is_err());
}

#[test]
#[ignore = "needs Isct-Data in ISCT_DATA_DIR"]
fn isct_data_department_guide_must_match_its_declared_admission_cohort() {
    let mut official: Value = serde_json::from_str(&isct_data("departments-v2/2026.json"))
        .expect("official 2026 guide data");
    assert_eq!(official["admissionYear"], 2026);
    assert!(official["source"][0]["url"]
        .as_str()
        .unwrap()
        .contains("/guide/guide_2026/"));

    // A mismatched cohort label must not silently relabel the real 2026
    // recommendations as 2025 recommendations.
    official["admissionYear"] = 2025.into();
    let error = validate_departments(&official.to_string()).unwrap_err();
    assert!(
        error.to_string().contains("does not match admissionYear"),
        "{error}"
    );
}

#[test]
#[ignore = "needs Isct-Data in ISCT_DATA_DIR"]
fn isct_data_admission_year_2025_selects_only_the_real_guide_2025_dataset() {
    let index: Value = serde_json::from_str(&isct_data("index.json")).unwrap();
    assert_eq!(
        index["admissionYears"]["2025"]["departmentsV2"]["source"],
        "departments-v2/2025.json"
    );
    assert_ne!(
        index["admissionYears"]["2025"]["departmentsV2"]["source"],
        index["admissionYears"]["2026"]["departmentsV2"]["source"]
    );

    let (calendar, departments) = fixture_selection(2026, 2025).unwrap();
    assert_eq!(calendar.academic_year, 2026);
    assert_eq!(departments.admission_year, 2025);
    assert_eq!(departments.departments.len(), 17);
    for source in &departments.source {
        let url = url::Url::parse(&source.url).unwrap();
        assert_eq!(url.scheme(), "https");
        assert_eq!(url.host_str(), Some("www.titech.ac.jp"));
        assert!(url.path().starts_with("/guide/guide_2025/gakubu1/"));
        assert!(!url.path().contains("guide_2026"));
    }
    for department in &departments.departments {
        let url = url::Url::parse(&department.guide_pdf).unwrap();
        assert_eq!(url.host_str(), Some("www.titech.ac.jp"));
        assert!(url.path().starts_with("/guide/guide_2025/gakubu1/pdf/26-"));
        assert!(url.path().ends_with(".pdf"));
        assert!(!url.path().contains("guide_2026"));
    }

    let cs = departments
        .departments
        .iter()
        .find(|department| department.id == "cs")
        .unwrap();
    assert_eq!(
        cs.guide_pdf,
        "https://www.titech.ac.jp/guide/guide_2025/gakubu1/pdf/26-13.pdf"
    );
    assert_eq!(cs.recommended.len(), 39);
    assert!(cs.recommended.iter().any(|course| {
        course.code == "CSC.Z399"
            && course.group == "R"
            && serde_json::to_value(&course.mark).unwrap() == "required"
    }));

    // The 2026 cohort's guide is its own, with the documented CS course.
    let (_, departments_2026) = fixture_selection(2026, 2026).unwrap();
    assert_eq!(departments_2026.admission_year, 2026);
    assert_eq!(departments_2026.departments.len(), 17);
    let cs_2026 = departments_2026
        .departments
        .iter()
        .find(|department| department.id == "cs")
        .unwrap();
    assert!(cs_2026
        .recommended
        .iter()
        .any(|course| course.code == "CSC.T241"
            && course.group == "A"
            && matches!(course.mark, Some(RecommendationMark::Recommended))));

    // The published bytes themselves carry the same audited cohort.
    let raw: Value = serde_json::from_str(&isct_data("departments-v2/2025.json")).unwrap();
    assert_eq!(raw["admissionYear"], 2025);
}

#[test]
#[ignore = "needs Isct-Data in ISCT_DATA_DIR"]
fn isct_data_stored_recommendations_are_namespaced_and_tagged_by_admission_cohort() {
    let (calendar, departments_2025) = fixture_selection(2026, 2025).unwrap();
    let (_, departments_2026) = fixture_selection(2026, 2026).unwrap();
    let mut connection = migrations::open_in_memory().expect("both schemas");
    commit_on(&mut connection, |tx| {
        apply_reference(tx, Some(&calendar), Some(&departments_2025))
    })
    .map(|(changed, _)| changed)
    .unwrap();
    commit_on(&mut connection, |tx| {
        apply_reference(tx, Some(&calendar), Some(&departments_2026))
    })
    .map(|(changed, _)| changed)
    .unwrap();

    let mut statement = connection
        .prepare(
            "SELECT id,value FROM recommended_courses
             WHERE json_extract(value,'$.code')='CSC.T241' AND json_extract(value,'$.group')='A'",
        )
        .unwrap();
    let rows = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(rows.len(), 2, "both real cohorts must remain stored");
    for (expected_year, expected_guide) in [(2025, "guide_2025"), (2026, "guide_2026")] {
        let expected_id = format!("cohort:{expected_year}:recommended:cs:CSC.T241:A");
        let (_, raw) = rows.iter().find(|(id, _)| id == &expected_id).unwrap();
        let value: Value = serde_json::from_str(raw).unwrap();
        assert_eq!(value["admissionYear"], expected_year);
        assert_eq!(value["departmentId"], "cs");
        assert!(value["provenance"]["guidePdf"]
            .as_str()
            .unwrap()
            .contains(&format!("/guide/{expected_guide}/gakubu1/")));
    }
}

#[test]
#[ignore = "needs Isct-Data in ISCT_DATA_DIR"]
fn isct_data_subscription_update_is_idempotent_and_changes_only_the_edited_day() {
    let (calendar, departments) = fixture_selection(2026, 2026).expect("official fixture data");
    let mut connection = migrations::open_in_memory().expect("both schemas");

    assert!(
        commit_on(&mut connection, |tx| apply_reference(
            tx,
            Some(&calendar),
            Some(&departments)
        ))
        .map(|(changed, _)| changed)
        .unwrap()
            > 0
    );
    assert_eq!(
        commit_on(&mut connection, |tx| apply_reference(
            tx,
            Some(&calendar),
            Some(&departments)
        ))
        .map(|(changed, _)| changed)
        .unwrap(),
        0,
        "the same source hash must not rewrite rows"
    );

    let mut changed = calendar.clone();
    changed.days[0].label.en = Some("Updated official label".into());
    assert_eq!(
        commit_on(&mut connection, |tx| apply_reference(
            tx,
            Some(&changed),
            Some(&departments)
        ))
        .map(|(changed, _)| changed)
        .unwrap(),
        1,
        "one changed calendar day must produce one changed row"
    );
}

#[test]
#[ignore = "needs Isct-Data in ISCT_DATA_DIR"]
fn isct_data_calendar_v2_preserves_disjoint_teaching_ranges_and_rejects_exam_overlap() {
    let mut raw: Value = serde_json::from_str(&isct_data("academic-calendar/2026.json")).unwrap();
    raw["schemaVersion"] = 2.into();
    raw["teachingRanges"] = serde_json::json!({});
    for q in ["1Q", "2Q", "3Q", "4Q"] {
        raw["teachingRanges"][q] = serde_json::json!([raw["quarters"][q].clone()]);
    }
    raw["teachingRanges"]["1Q"] = serde_json::json!([
        {"start":"2026-04-07","end":"2026-05-27"},
        {"start":"2026-05-30","end":"2026-06-01"},
        {"start":"2026-06-03","end":"2026-06-03"}
    ]);
    let calendar = validate_academic_calendar(&raw.to_string()).unwrap();
    assert_eq!(calendar.teaching_ranges["1Q"].len(), 3);

    let mut raw: Value = serde_json::from_str(include_str!(
        "../../tests/fixtures/subscriptions/data/2026/academic-calendar.json"
    ))
    .unwrap();
    raw["teachingRanges"]["1Q"][1]["start"] = raw["teachingRanges"]["1Q"][0]["end"].clone();
    assert!(validate_academic_calendar(&raw.to_string()).is_err());
}

#[test]
#[ignore = "needs Isct-Data in ISCT_DATA_DIR"]
fn isct_data_independent_calendar_refresh_does_not_remove_guide_recommendations() {
    let (calendar, departments) = fixture_selection(2026, 2026).unwrap();
    let mut connection = migrations::open_in_memory().unwrap();
    commit_on(&mut connection, |tx| {
        apply_reference(tx, Some(&calendar), Some(&departments))
    })
    .map(|(changed, _)| changed)
    .unwrap();
    let count = |db: &Connection| {
        db.query_row(
            "SELECT COUNT(*) FROM recommended_courses WHERE deleted_at IS NULL",
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap()
    };
    let before = count(&connection);
    assert!(before > 0);
    commit_on(&mut connection, |tx| {
        apply_reference(tx, Some(&calendar), None)
    })
    .map(|(changed, _)| changed)
    .unwrap();
    assert_eq!(count(&connection), before);
    assert_eq!(
        commit_on(&mut connection, |tx| apply_reference(
            tx,
            None,
            Some(&departments)
        ))
        .map(|(changed, _)| changed)
        .unwrap(),
        0
    );
}

#[test]
#[ignore = "needs Isct-Data in ISCT_DATA_DIR"]
fn isct_data_curriculum_map_courses_do_not_require_invented_groups_or_credits() {
    let mut raw: Value = serde_json::from_str(&isct_data("departments-v2/2026.json")).unwrap();
    raw["departments"][0]["recommended"] = serde_json::json!([{
        "category":{"ja":"科目体系図"}, "level":200, "code":"EXAMPLE.C201",
        "title":{"ja":"体系図掲載科目"}, "sourcePages":[3], "sourceKind":"curriculum-map"
    }]);
    let parsed = validate_departments(&raw.to_string()).unwrap();
    let row = &parsed.departments[0].recommended[0];
    assert!(row.group.is_empty());
    assert!(row.credits.is_none());
    assert!(row.mark.is_none());
    assert_eq!(row.source_pages, [3]);
    assert_eq!(row.source_kind.as_deref(), Some("curriculum-map"));
    raw["departments"][0]["recommended"][0]["sourcePages"] = serde_json::json!([0]);
    assert!(validate_departments(&raw.to_string()).is_err());
}

/// Format 2's `codeAlias` (`d/ty6xqz`): the study guide of 地球惑星科学系
/// prints 物理数学I as EPS.P201 and notes it is taught as PHY.M204. Format 1
/// is not read (`d/vx44pa`), and an alias repeating the row's own code or
/// not shaped like a code is refused.
#[test]
#[ignore = "needs Isct-Data in ISCT_DATA_DIR"]
fn isct_data_study_guides_of_format_2_carry_the_code_a_course_is_taught_under() {
    let guide = validate_departments(&isct_data("departments-v2/2025.json")).unwrap();
    let eps = guide
        .departments
        .iter()
        .find(|department| department.id == "eps")
        .unwrap();
    let row = eps
        .recommended
        .iter()
        .find(|row| row.code == "EPS.P201")
        .unwrap();
    assert_eq!(row.code_alias, ["PHY.M204"]);
    assert_eq!(row.group, "B");
    assert!(matches!(row.mark, Some(RecommendationMark::Recommended)));
    // Stored rows keep the alias for the finder.
    assert_eq!(
        serde_json::to_value(row).unwrap()["codeAlias"],
        json!(["PHY.M204"])
    );

    let raw: Value = serde_json::from_str(&isct_data("departments-v2/2025.json")).unwrap();
    let mut format_1 = raw.clone();
    format_1["schemaVersion"] = 1.into();
    assert!(validate_departments(&format_1.to_string()).is_err());
    let (department, course) = raw["departments"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .find_map(|(d, department)| {
            let rows = department["recommended"].as_array()?;
            let c = rows.iter().position(|row| row["code"] == "EPS.P201")?;
            Some((d, c))
        })
        .unwrap();
    for alias in [
        json!(["EPS.P201"]),
        json!(["PHY.M204", "PHY.M204"]),
        json!(["PHY-M204"]),
    ] {
        let mut bad = raw.clone();
        bad["departments"][department]["recommended"][course]["codeAlias"] = alias.clone();
        assert!(validate_departments(&bad.to_string()).is_err(), "{alias}");
    }
}

/// The registry as published: every code belongs to one subject, a merge
/// points at a subject that exists, and a dangling or circular merge, a code
/// in two subjects or a subject with neither codes nor a merge is refused.
#[test]
#[ignore = "needs Isct-Data in ISCT_DATA_DIR"]
fn isct_data_the_subject_registry_validates_its_ids_codes_and_merges() {
    let registry = validate_subjects(&isct_data("subjects/v1/subjects.json")).unwrap();
    assert!(registry.subjects.len() > 4000);
    let raw: Value = serde_json::from_str(&isct_data("subjects/v1/subjects.json")).unwrap();
    let with = |subjects: Value| {
        let mut changed = raw.clone();
        changed["subjects"] = subjects;
        validate_subjects(&changed.to_string())
    };
    assert!(with(json!([
        {"id": "3f9a1c07", "codes": ["PHY.M204", "EPS.P201"]},
        {"id": "0b22e4d1", "mergedInto": "3f9a1c07"}
    ]))
    .is_ok());
    for bad in [
        json!([{"id": "0b22e4d1", "mergedInto": "3f9a1c07"}]),
        json!([{"id": "0b22e4d1", "mergedInto": "3f9a1c08"}, {"id": "3f9a1c08", "mergedInto": "0b22e4d1"}]),
        json!([{"id": "3f9a1c07", "codes": ["PHY.M204"]}, {"id": "0b22e4d1", "codes": ["PHY.M204"]}]),
        json!([{"id": "3f9a1c07"}]),
        json!([{"id": "3F9A1C07", "codes": ["PHY.M204"]}]),
    ] {
        assert!(with(bad.clone()).is_err(), "{bad}");
    }
}
