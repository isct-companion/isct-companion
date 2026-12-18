use super::*;
use crate::data::DataStore;
use uuid::Uuid;

const INDEX:&str="https://raw.githubusercontent.com/isct-companion/Isct-Data/3b1d91234f7e86a91675fbc1acaa8b1e378e1842/index.json";

fn store(name: &str) -> DataStore {
    let path = std::env::temp_dir().join(format!("isct-reference-{name}-{}", Uuid::new_v4()));
    DataStore::initialize_dir(path).unwrap().0
}

fn state(store: &DataStore, kind: &str, year: i32) -> Option<KeyState> {
    store
        .write(None, |transaction| {
            sync_state::get(transaction, &reference_key(kind, year_scope(kind, year)))
        })
        .unwrap()
}

fn rows(store: &DataStore, kind: &str, year: i32) -> usize {
    store
        .write(None, |transaction| {
            stored_rows(transaction, kind, year_scope(kind, year))
        })
        .unwrap()
}

async fn read(
    store: &DataStore,
    probes: &IndexProbes,
    kind: &str,
    year: i32,
    index: &str,
) -> KeyEnd {
    let lease =
        Lease::detached(store, reference_key(kind, year_scope(kind, year))).with_locator(index);
    let end = read_reference(&lease, probes).await;
    lease.ending(&end).write();
    end
}

#[tokio::test]
#[ignore = "reads a published Isct-Data release over HTTPS"]
async fn isct_data_refresh_renews_recovers_and_preserves_rows_on_failure() {
    let store = store("refresh");
    let probes = IndexProbes::default();
    let kind = "calendar";
    let lease = Lease::detached(&store, reference_key(kind, FileScope::AcademicYear(2026)))
        .with_locator(INDEX);
    lease.cancel.cancel();
    assert!(matches!(
        read_reference(&lease, &probes).await,
        KeyEnd::Cancelled { .. }
    ));
    assert!(state(&store, kind, 2026).is_none());
    let refresh = || read(&store, &probes, kind, 2026, INDEX);
    assert!(matches!(refresh().await,KeyEnd::Done{changed} if changed>0));
    let count = rows(&store, kind, 2026);
    assert!(count > 0);
    assert!(matches!(refresh().await, KeyEnd::Done { changed: 0 }));
    store
        .write(None, |tx| {
            tx.execute("DELETE FROM academic_calendar", [])?;
            Ok::<_, DataError>(())
        })
        .unwrap();
    assert!(matches!(refresh().await,KeyEnd::Done{changed} if changed>0));
    // The real calendar is not an index. A failed refresh must preserve its rows.
    let calendar = INDEX.replace("index.json", "academic-calendar/2026.json");
    assert!(matches!(
        read(&store, &probes, kind, 2026, &calendar).await,
        KeyEnd::Failed { .. }
    ));
    assert_eq!(rows(&store, kind, 2026), count);
    assert!(state(&store, kind, 2026).unwrap().next_eligible.is_some());
    assert!(matches!(refresh().await, KeyEnd::Done { .. }));
    assert_eq!(state(&store, kind, 2026).unwrap().failures, 0);
}

#[tokio::test]
#[ignore = "reads a published Isct-Data release over HTTPS"]
async fn isct_data_a_year_without_a_published_catalog_is_read_without_failing() {
    // This release publishes a 2025 calendar but no 2025 courses; viewing a
    // 2025 quarter must not leave the refresh failing and retrying.
    let store = store("not-published");
    let probes = IndexProbes::default();
    for _ in 0..2 {
        assert!(matches!(
            read(&store, &probes, COURSES_KIND, 2025, INDEX).await,
            KeyEnd::Done { changed: 0 }
        ));
        let state = state(&store, COURSES_KIND, 2025).unwrap();
        assert_eq!((state.failures, state.last_error), (0, None));
        assert!(state.next_eligible.is_none() && state.fetched_at.is_some());
    }
}

#[tokio::test]
#[ignore = "reads a published Isct-Data release over HTTPS"]
async fn isct_data_the_study_guide_follows_the_admission_year_and_stays_fresh_for_a_year() {
    let store = store("study-guide");
    store
        .put_workspace_setting("selectedTerm", json!("2026-3Q"))
        .unwrap();
    // No admission year: the guide is not read, and no other cohort's
    // guide stands in for it.
    let followed_kinds = |store: &DataStore| {
        followed(&store.load_workspace().unwrap())
            .into_iter()
            .filter_map(|(kind, scope, _)| Some((kind, scope.year()?)))
            .collect::<Vec<_>>()
    };
    assert!(!followed_kinds(&store)
        .iter()
        .any(|(kind, _)| kind == "departments"));
    store
        .put_workspace_setting("academicProfile", json!({"admissionYear": 2025}))
        .unwrap();
    assert!(followed_kinds(&store).contains(&("departments".into(), 2025)));

    assert!(matches!(
        read(&store, &IndexProbes::default(), "departments", 2025, INDEX).await,
        KeyEnd::Done { .. }
    ));
    assert!(rows(&store, "departments", 2025) > 0);
    let fetched = state(&store, "departments", 2025)
        .unwrap()
        .fetched_at
        .unwrap();
    let due_at = |now| {
        store
            .write(None, |transaction| {
                reference_due(
                    transaction,
                    &reference_key("departments", FileScope::AdmissionYear(2025)),
                    "departments",
                    FileScope::AdmissionYear(2025),
                    INDEX,
                    now,
                )
                .map(|(due, _)| due)
            })
            .unwrap()
    };
    assert_eq!(due_at(fetched + chrono::Duration::days(364)), Due::Fresh);
    assert_eq!(due_at(fetched + chrono::Duration::days(365)), Due::Stale);
}

#[test]
fn selected_term_and_disabled_subscriptions_determine_what_is_read() {
    let store = store("year");
    store
        .put_workspace_setting("selectedTerm", json!("2031-1Q"))
        .unwrap();
    store.put_user_record("subscriptions",json!({"id":"subscription:public:calendar","kind":"calendar","enabled":false,"url":INDEX})).unwrap();
    let workspace = store.load_workspace().unwrap();
    let keys = followed(&workspace);
    assert!(!keys.iter().any(|(kind, _, _)| kind == "calendar"));
    assert!(keys
        .iter()
        .any(|(kind, scope, _)| kind == COURSES_KIND && scope.year() == Some(2031)));
    assert_eq!(subscription_views(&workspace)["calendar"]["year"], 2031);
}

#[test]
fn data_errors_keep_their_reference_category() {
    assert!(matches!(
        ReferenceError::from(DataError::Conflict("stale".into())),
        ReferenceError::Conflict(message) if message == "stale"
    ));
    assert!(matches!(
        ReferenceError::from(DataError::Compatibility("old".into())),
        ReferenceError::Compatibility(message) if message == "old"
    ));
    assert!(matches!(
        ReferenceError::from(DataError::InvalidInput("bad".into())),
        ReferenceError::InvalidInput(message) if message == "bad"
    ));
    assert!(matches!(
        ReferenceError::from(DataError::Storage("disk".into())),
        ReferenceError::Storage(message) if message == "disk"
    ));
}
