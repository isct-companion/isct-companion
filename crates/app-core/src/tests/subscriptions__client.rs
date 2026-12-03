use super::*;
use crate::subscriptions::tests::{
    FIXTURE_ACADEMIC_CALENDAR_2026, FIXTURE_COURSES_2026_LEGACY,
    FIXTURE_COURSES_2026_UNDERGRADUATE_1, FIXTURE_DEPARTMENTS_2025, FIXTURE_DEPARTMENTS_2026,
    FIXTURE_INDEX, FIXTURE_SUBJECTS, ISCT_DATA_INDEX,
};

const FIXTURE_INDEX_HASH: &str = include_str!("../../tests/fixtures/subscriptions/index.sha256");
const ISCT_DATA_INDEX_HASH: &str = include_str!("../../tests/fixtures/isct-data/index.sha256");

#[test]
fn frozen_fixture_manifest_hashes_match_every_source() {
    assert_eq!(
        data_encoding::HEXLOWER.encode(&Sha256::digest(FIXTURE_INDEX.as_bytes())),
        FIXTURE_INDEX_HASH.trim()
    );
    let index: SubscriptionIndex = serde_json::from_str(FIXTURE_INDEX).unwrap();
    let year = index.academic_years.get("2026").unwrap();
    assert_eq!(
        content_hash(&serde_json::from_str(FIXTURE_ACADEMIC_CALENDAR_2026).unwrap()).unwrap(),
        year.academic_calendar.hash
    );
}

/// The Isct-Data copies are the published bytes: each hashes to what the
/// index declares for it, and the index names the paths Core reads.
#[test]
fn isct_data_fixtures_match_the_index_they_were_published_with() {
    assert_eq!(
        data_encoding::HEXLOWER.encode(&Sha256::digest(ISCT_DATA_INDEX.as_bytes())),
        ISCT_DATA_INDEX_HASH.trim()
    );
    let index: SubscriptionIndex = serde_json::from_str(ISCT_DATA_INDEX).unwrap();
    let guide = |year: &str| index.admission_years[year].departments_v2.clone().unwrap();
    let courses = &index.academic_years["2026"].courses;
    let course = |path: &str| {
        courses
            .iter()
            .find(|source| source.source == path)
            .unwrap()
            .clone()
    };
    for (source, raw) in [
        (guide("2025"), FIXTURE_DEPARTMENTS_2025),
        (guide("2026"), FIXTURE_DEPARTMENTS_2026),
        (index.subjects["1"].clone(), FIXTURE_SUBJECTS),
        (
            course("courses/2026/undergraduate-1.json"),
            FIXTURE_COURSES_2026_UNDERGRADUATE_1,
        ),
        (
            course("courses/2026/legacy.json"),
            FIXTURE_COURSES_2026_LEGACY,
        ),
    ] {
        verify_source_hash(raw, &source.hash)
            .unwrap_or_else(|error| panic!("{}: {error}", source.source));
    }
    // Every course file of the year has a path Core accepts.
    assert!(courses
        .iter()
        .all(|source| course_path_group(&source.source, 2026).is_some()));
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
