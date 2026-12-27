use super::*;
use app_rules::views::syllabus::{SyllabusBook, SyllabusPart};

const INDEX: &str = "https://raw.githubusercontent.com/isct-companion/Isct-Data/15bf3dd86171a58b1502908ed062f1d607f1f80a/index.json";
/// No server answers here, so only what is stored can.
const OFFLINE: &str = "https://127.0.0.1:9/index.json";

/// Only the catalog's word makes a syllabus unwritten: what it does not know
/// of may be on the school's page (2025 has no catalog and no list).
#[test]
fn an_unwritten_syllabus_is_the_catalogs_word() {
    let store = app_local::test_support::data("isct-syllabus-unwritten");
    let mut before = app_local::test_support::science("202602454");
    before.as_object_mut().unwrap().remove("syllabusWritten");
    let written = ["202627792", "202602429"].map(app_local::test_support::science);
    store
        .catalog_upsert_offerings(&[written.as_slice(), &[before]].concat())
        .unwrap();
    let unwritten = ["202627792", "202602429", "202602454", "202500001"]
        .map(|offering| store.syllabus_unwritten(offering).unwrap());
    assert_eq!(unwritten, [true, false, false, false]);
}

#[tokio::test]
#[ignore = "reads a published Isct-Data release over HTTPS"]
async fn isct_data_a_syllabus_is_read_once_and_answers_offline_after_that() {
    let store = app_local::test_support::data("isct-syllabus");
    let now = app_infra::clock::now();
    let read = |index: &'static str, offering: &'static str, now| {
        let store = &store;
        async move { file(store, index, offering, now).await }
    };

    // Nothing stored and no network is a failure, never "no syllabus".
    assert!(matches!(
        read(OFFLINE, "202601740", now).await,
        Err(ReferenceError::Network(_))
    ));
    let published = read(INDEX, "202601740", now).await.unwrap().unwrap();
    let view = syllabus(&published, "202601740", "ja").unwrap().unwrap();
    let shares: Vec<_> = view.grading.iter().map(|item| item.percent).collect();
    assert_eq!(shares, [Some(30), Some(70)]);
    assert_eq!(
        view.textbooks[0],
        SyllabusBook {
            title: "実験を安全に行うために".into(),
            detail: "第８版 · 化学同人".into(),
            isbn: Vec::new(),
        }
    );
    assert_eq!(
        (view.lessons.len(), view.more, view.unread),
        (7, vec![SyllabusPart::OfficeHours], Vec::new())
    );
    // A share the data could not settle is unknown, not absent.
    let view = syllabus(&published, "202601747", "ja").unwrap().unwrap();
    assert_eq!(view.unread, [SyllabusPart::Grading]);
    assert!(view.grading_differs);

    // Rows the school left blank or wrote twice are not shown.
    for (offering, lessons, related) in [("202602164", 7, None), ("202601737", 14, Some(5))] {
        let file = read(INDEX, offering, now).await.unwrap().unwrap();
        let view = syllabus(&file, offering, "ja").unwrap().unwrap();
        assert_eq!(view.lessons.len(), lessons, "{offering}");
        assert!(related.is_none_or(|count| view.related.len() == count));
    }

    // The same file holds its neighbours, and an old list still answers
    // while the network is gone.
    for later in [Duration::zero(), LIST_TTL * 2] {
        assert_eq!(
            read(OFFLINE, "202601741", now + later).await.unwrap(),
            Some(published.clone())
        );
    }
    // A file published again since the list was read is read by a new list.
    let list = "syllabus/2026/files.json";
    let mut stale = store.syllabus_file(list).unwrap().unwrap();
    stale.data["files"]["20260174"] = "0".repeat(64).into();
    stale.hash = "0".repeat(64);
    store.put_syllabus_file(list, &stale).unwrap();
    assert_eq!(
        read(OFFLINE, "202601740", now).await.unwrap(),
        Some(published.clone()),
        "the earlier copy answers when the new one cannot be read"
    );
    assert_eq!(
        read(INDEX, "202601740", now).await.unwrap(),
        Some(published)
    );
    // The list names no such file, and 2025 has no syllabi at all.
    assert!(read(INDEX, "202699999", now).await.unwrap().is_none());
    assert!(read(INDEX, "202500001", now).await.unwrap().is_none());
}
