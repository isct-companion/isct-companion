use super::*;
use crate::subscriptions::tests::isct_data;

/// Each published file hashes, the way Core checks a download, to what the
/// index declares for it, and the index names the paths Core reads.
#[test]
#[ignore = "needs Isct-Data in ISCT_DATA_DIR"]
fn isct_data_files_match_the_index_they_were_published_with() {
    let index: SubscriptionIndex = serde_json::from_str(&isct_data("index.json")).unwrap();
    let guide = |year: &str| index.admission_years[year].departments_v2.clone().unwrap();
    let courses = &index.academic_years["2026"].courses;
    for source in [
        index.academic_years["2026"].academic_calendar.clone(),
        guide("2025"),
        guide("2026"),
        index.subjects["1"].clone(),
    ] {
        verify_source_hash(&isct_data(&source.source), &source.hash)
            .unwrap_or_else(|error| panic!("{}: {error}", source.source));
    }
    let mut ids = std::collections::HashSet::new();
    for source in courses {
        let group = course_path_group(&source.source, 2026).expect("published course path");
        let raw = isct_data(&source.source);
        verify_source_hash(&raw, &source.hash).unwrap_or_else(|e| panic!("{}: {e}", source.source));
        let file = validate_course_file(&raw, 2026, group)
            .unwrap_or_else(|e| panic!("{}: {e}", source.source));
        for offering in file.offerings {
            assert!(
                ids.insert(offering.id.clone()),
                "{}: duplicate {}",
                source.source,
                offering.id
            );
        }
    }
    assert!(!ids.is_empty());
}

#[test]
fn exam_paths_select_their_own_feed_kind() {
    let exams = ExamFeedKind::Exams;
    let classes = ExamFeedKind::ExamWeekClasses;
    assert_eq!(
        exam_scope("exam-week-classes/graduate/2026-2q.json", 2026, classes),
        Some(("graduate".into(), "2q".into()))
    );
    assert_eq!(
        exam_scope("exam-week-classes/graduate/2026-2q.json", 2026, exams),
        None
    );
    assert_eq!(
        exam_scope("exam/graduate/2026-2q.json", 2026, classes),
        None
    );
}
