use super::*;

/// Two LMS courses of one offering are one course. Its merged row must come
/// out the same every time, or each merge would write it again and tell every
/// shell that the courses changed.
#[test]
fn a_course_two_lms_courses_name_merges_to_one_row_every_time() {
    let lms = |id: u64| {
        json!({"id":format!("lms:{id}"),"lmsId":id,"year":2026,"quarters":["3Q"],
            "title":{"ja":"力学"},"rev":1,"updatedAt":"2026-10-01T00:00:00Z"})
    };
    let lms_courses = [lms(41), lms(42), lms(43)];
    let merged = || {
        let rows = merged_rows(Sources {
            // The person's own course, which names no LMS course itself.
            workspace: json!({"settings":{},"memberships":[],"terms":[],"courses":[
                {"id":"own","termId":"2026-3Q","title":"力学","meetings":[],"source":{"provider":"manual"}}
            ]}),
            descriptions: &[],
            plans: &[],
            lms_courses: &lms_courses,
            lms_links: [41, 42, 43].map(|id| (id, "own".to_owned())).into(),
            catalog: &HashMap::new(),
        })
        .unwrap();
        let course = rows.iter().find(|row| row.kind == "course").unwrap();
        serde_json::from_str::<Value>(&course.value).unwrap()
    };
    let first = merged();
    assert_eq!(first["sourceKey"], "lms:default:course:41");
    assert_eq!(first["lmsCourseId"], 43);
    for _ in 0..20 {
        assert_eq!(merged(), first);
    }
}
