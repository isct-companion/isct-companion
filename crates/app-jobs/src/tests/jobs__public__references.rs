use super::*;
use app_local::store::DataStore;
use app_rules::freshness::reference::{followed, reference_key, subscription_views, year_scope};
use serde_json::json;

const INDEX:&str="https://raw.githubusercontent.com/isct-companion/Isct-Data/3b1d91234f7e86a91675fbc1acaa8b1e378e1842/index.json";

fn store(name: &str) -> DataStore {
    app_local::test_support::data(&format!("isct-reference-{name}"))
}

fn state(store: &DataStore, kind: &str, year: i32) -> Option<KeyState> {
    app_local::test_support::key_state(store, &reference_key(kind, year_scope(kind, year)))
}

fn has_rows(store: &DataStore, kind: &str, year: i32) -> bool {
    store
        .read(|connection| has_stored_rows(connection, kind, year_scope(kind, year)))
        .unwrap()
}

async fn read(
    store: &DataStore,
    probes: &IndexProbes,
    kind: &str,
    year: i32,
    index: &str,
) -> KeyEnd {
    let lease = Lease::detached(store, reference_key(kind, year_scope(kind, year)));
    let end = read_from_index(&lease, index, probes).await;
    lease.ending(&end).write();
    end
}

#[tokio::test]
#[ignore = "reads a published Isct-Data release over HTTPS"]
async fn isct_data_refresh_renews_recovers_and_preserves_rows_on_failure() {
    let store = store("refresh");
    let probes = IndexProbes::default();
    let kind = "calendar";
    let lease = Lease::detached(&store, reference_key(kind, FileScope::AcademicYear(2026)));
    lease.cancel.cancel();
    assert!(matches!(
        read_from_index(&lease, INDEX, &probes).await,
        KeyEnd::Cancelled { .. }
    ));
    assert!(state(&store, kind, 2026).is_none());
    let refresh = || read(&store, &probes, kind, 2026, INDEX);
    assert!(matches!(refresh().await,KeyEnd::Done{changed} if changed>0));
    assert!(has_rows(&store, kind, 2026));
    let rows = || -> i64 {
        store
            .test_connection()
            .query_row("SELECT COUNT(*) FROM academic_calendar", [], |row| row.get(0))
            .unwrap()
    };
    let count = rows();
    assert!(matches!(refresh().await, KeyEnd::Done { changed: 0 }));
    store
        .write(None, |tx| {
            tx.execute("DELETE FROM academic_calendar", [])?;
            Ok::<_, DataError>(())
        })
        .unwrap();
    assert!(!has_rows(&store, kind, 2026));
    assert!(matches!(refresh().await,KeyEnd::Done{changed} if changed>0));
    // The real calendar is not an index. A failed refresh must preserve its rows.
    let calendar = INDEX.replace("index.json", "academic-calendar/2026.json");
    assert!(matches!(
        read(&store, &probes, kind, 2026, &calendar).await,
        KeyEnd::Failed { .. }
    ));
    assert_eq!(rows(), count);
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
            .filter_map(|(kind, scope)| Some((kind, scope.year()?)))
            .collect::<Vec<_>>()
    };
    assert!(!followed_kinds(&store)
        .iter()
        .any(|(kind, _)| kind == "departments"));
    store
        .put_workspace_setting("academicProfile", json!({"admissionYear": 2025}))
        .unwrap();
    assert!(followed_kinds(&store).contains(&("departments".into(), 2025)));

    let read_guide = async |index: &str| {
        assert!(matches!(
            read(&store, &IndexProbes::default(), "departments", 2025, index).await,
            KeyEnd::Done { .. }
        ));
        assert!(has_rows(&store, "departments", 2025));
        state(&store, "departments", 2025)
            .unwrap()
            .fetched_at
            .unwrap()
    };
    let due_at = |now| {
        store
            .write(None, |transaction| {
                reference_due(
                    transaction,
                    &reference_key("departments", FileScope::AdmissionYear(2025)),
                    "departments",
                    FileScope::AdmissionYear(2025),
                    now,
                )
                .map(|(due, _)| due)
            })
            .unwrap()
    };
    // A guide from any other index is read again from the public one.
    let fetched = read_guide(INDEX).await;
    assert_eq!(due_at(fetched), Due::Stale);
    let fetched = read_guide(PUBLIC_INDEX).await;
    let days = chrono::Duration::days;
    assert_eq!(due_at(fetched + days(364)), Due::Fresh);
    assert_eq!(due_at(fetched + days(365)), Due::Stale);
    // One whose rows are gone is read again at once.
    store
        .write(None, |transaction| {
            for table in ["departments", "recommended_courses"] {
                let sql = format!("DELETE FROM {table} WHERE id LIKE 'cohort:2025:%'");
                transaction.execute(&sql, [])?;
            }
            Ok::<_, DataError>(())
        })
        .unwrap();
    assert_eq!(due_at(fetched + days(1)), Due::Stale);
}

#[test]
fn selected_term_and_disabled_subscriptions_determine_what_is_read() {
    let store = store("year");
    store
        .put_workspace_setting("selectedTerm", json!("2031-1Q"))
        .unwrap();
    store.put_user_record("subscriptions",json!({"id":"subscription:public:calendar","kind":"calendar","enabled":false,"url":PUBLIC_INDEX})).unwrap();
    let workspace = store.load_workspace().unwrap();
    let keys = followed(&workspace);
    assert!(!keys.iter().any(|(kind, _)| kind == "calendar"));
    assert!(keys.iter().any(|(kind, _)| kind == "exams"));
    assert!(keys
        .iter()
        .any(|(kind, scope)| kind == COURSES_KIND && scope.year() == Some(2031)));
    assert_eq!(subscription_views(&workspace)["calendar"]["year"], 2031);
}

/// The Isct-Data lane's pause and backoff, and the demo's network gate, key on
/// `Host::IsctData`: the public index has to live on that host, or moving the
/// data leaves both pointing at a host nothing reads from.
#[test]
fn the_public_index_lives_on_the_isct_data_host() {
    use app_school::hosts::Host;
    let index = url::Url::parse(app_rules::freshness::reference::PUBLIC_INDEX).unwrap();
    assert_eq!(Host::of(&index), Some(Host::IsctData));
}
