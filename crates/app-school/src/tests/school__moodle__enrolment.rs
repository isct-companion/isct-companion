use super::*;

/// Moodle states a flag as `1` and leaves a date or a name `null`. One such
/// record must not keep the whole course list from committing; only one
/// without an id does.
#[test]
fn a_course_reads_whatever_type_its_other_fields_have() {
    let odd = json!({"id": 42, "shortname": "SYN.T001[2026]", "fullname": null, "idnumber": null,
        "coursecategory": "3", "startdate": null, "enddate": null, "viewurl": null, "hidden": 1});
    let plain = json!({"id": 43, "shortname": "SYN.T002[2026]", "hidden": false});
    let read = |listed| validate_enrolment("ja".into(), listed, Vec::new());
    let courses = read(vec![odd, plain.clone()]).unwrap().courses;
    assert_eq!(courses.len(), 2);
    assert_eq!((courses[0].fullname.as_str(), courses[0].coursecategory), ("SYN.T001[2026]", 3));
    assert_eq!(courses[0].viewurl, format!("{LMS_WWWROOT}/course/view.php?id=42"));
    assert!(courses[0].hidden && !courses[1].hidden);
    assert!(read(vec![plain, json!({"id": null, "shortname": "SYN.T003[2026]"})]).is_err());
}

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
