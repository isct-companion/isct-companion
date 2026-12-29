use super::*;

fn asked(course_codes: &[&str], class_id: u32) -> SubjectQuery {
    let codes = course_codes.iter().map(|code| (*code).to_owned()).collect();
    SubjectQuery::course(codes, Some(class_id))
}

fn answer(code: &str) -> ResolvedSubject {
    serde_json::from_value(json!({
        "kind": "subject",
        "subject": {"code": code, "name": "微分積分学", "nameEn": null},
        "rows": [],
        "exams": []
    }))
    .unwrap()
}

/// Makes every kept answer `age` old.
async fn grow_old(folder: &Path, age: Duration) {
    let mut shelf = read_shelf(folder).await;
    for kept in shelf.values_mut() {
        kept.read_at = SystemTime::now() - age;
    }
    std::fs::write(folder.join(FILE), serde_json::to_vec(&shelf).unwrap()).unwrap();
}

#[tokio::test]
async fn a_kept_subject_answers_its_course_for_a_day_and_offline_for_a_month() {
    let folder = crate::test_support::folder("exam-kept").join("account");
    let course = asked(&["MTH.A202"], 202600010);
    keep(&folder, &course, &answer("MTH.A202")).await.unwrap();

    // Its page is read again by its own code; another class is another question.
    let page = SubjectQuery::subject("MTH.A202".into(), None);
    let other_class = asked(&["MTH.A202"], 202600011);
    let other = asked(&["CSC.T254"], 202600020);
    let found = |query, age| find(&folder, query, age);
    assert!(found(&course, MAX_AGE).await.is_some());
    assert!(found(&page, MAX_AGE).await.is_some());
    assert!(found(&other_class, MAX_AGE).await.is_none());

    grow_old(&folder, MAX_AGE + Duration::from_secs(1)).await;
    assert!(found(&course, MAX_AGE).await.is_none());
    assert!(found(&course, LIFETIME).await.is_some());

    // Keeping another drops what is past even offline use.
    grow_old(&folder, LIFETIME + Duration::from_secs(1)).await;
    keep(&folder, &other, &answer("CSC.T254")).await.unwrap();
    assert_eq!(read_shelf(&folder).await.len(), 2);

    forget(&folder).await.unwrap();
    assert!(found(&other, LIFETIME).await.is_none());
}

/// A file cut short or from another version costs a request, not the page.
#[tokio::test]
async fn an_unreadable_file_holds_nothing_and_is_replaced() {
    let folder = crate::test_support::folder("exam-kept-unreadable");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(FILE), b"{").unwrap();
    let course = asked(&["MTH.A202"], 202600010);
    assert!(find(&folder, &course, LIFETIME).await.is_none());

    keep(&folder, &course, &answer("MTH.A202")).await.unwrap();
    assert!(find(&folder, &course, MAX_AGE).await.is_some());
}
