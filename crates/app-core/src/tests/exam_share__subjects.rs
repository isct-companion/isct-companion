use super::*;

/// ScienceTokyoExam's resolve contract assigns class 202600010 to MTH.A202
/// even when the timetable supplied PHY.A201. The same subject returned as
/// a fuzzy hit must still be offered for confirmation.
#[test]
fn only_a_resolved_subject_opens_with_the_timetable_class() {
    let class = 202600010;
    let subject = json!({"code": "MTH.A202", "name": "微分積分学", "nameEn": null});
    let answer = |body| {
        serde_json::from_value::<ResolvedSubject>(body)
            .unwrap()
            .present(Some(class), ContentLanguage::Ja)
            .unwrap()
    };
    let ExamAnswer::Subject(page) = answer(json!({
        "kind": "subject",
        "subject": subject,
        "rows": [{"classIds": [class], "labels": [], "taughtIn": "1Q", "teachers": []}],
        "exams": []
    })) else {
        panic!("a resolved subject should open directly");
    };
    assert_eq!(page.subject.code, "MTH.A202");
    assert_eq!(page.class_id, Some(class));

    let ExamAnswer::Subjects(choices) = answer(json!({
        "kind": "candidates", "subjects": [subject], "truncated": false
    })) else {
        panic!("a single candidate still requires confirmation");
    };
    assert_eq!(choices.len(), 1);
    assert_eq!(choices[0].code, page.subject.code);
}
