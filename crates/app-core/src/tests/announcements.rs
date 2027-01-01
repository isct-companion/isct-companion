use crate::workspace::{WorkspaceIntent, WorkspaceService};
use app_infra::clock;
use app_local::store::{
    announcements::{running_app, store},
    DataStore,
};
use app_rules::{
    announcements::{
        feed::{parse, Announcement, Format},
        view, AnnouncementsView,
    },
    workspace::changes,
};
use chrono::{DateTime, Duration, Utc};

/// An alert active from `minutes_ago` until `until`, as the file publishes it.
fn alert(id: &str, minutes_ago: i64, until: DateTime<Utc>, closable: bool) -> Announcement {
    let file = serde_json::json!({"formatVersion": 2, "announcements": [{
        "id": id, "severity": "info",
        "startsAt": clock::now() - Duration::minutes(minutes_ago), "endsAt": until,
        "title": {"en": id}, "body": {"en": id}, "closable": closable
    }]});
    parse(&file.to_string(), Format::Current).unwrap().remove(0)
}

fn ids(view: &AnnouncementsView) -> Vec<&str> {
    view.items.iter().map(|item| item.id.as_str()).collect()
}

#[test]
fn a_closed_alert_stays_closed_across_reopen_and_one_that_may_not_be_closed_stays() {
    let directory = crate::test_support::folder("isct-announcements");
    let now = clock::now();
    let until = now + Duration::minutes(5);
    // Exercise the domain with records in storage. Publication schema checks
    // belong to isct-data-ops and the Isct-Data feed.
    let view_at = |data: &DataStore, at| {
        let fields = changes::loaded_fields([changes::WorkspaceChange::Announcements]);
        let (workspace, school, _) = data.view(&fields).unwrap();
        view(
            &school.announcements,
            &workspace.settings.locale,
            &school.dismissed_announcements,
            at,
            running_app(),
        )
    };
    {
        let data = DataStore::initialize_dir(directory.clone()).unwrap().0;
        data.write(None, |transaction| {
            store(
                transaction,
                &[
                    alert("older", 2, until, true),
                    alert("newer", 1, until, true),
                    alert("fixed", 3, until, false),
                ],
            )
        })
        .unwrap();
        let workspace = WorkspaceService::new(data.clone());
        assert_eq!(ids(&view_at(&data, now)), ["newer", "older", "fixed"]);
        for id in ["newer", "fixed"] {
            workspace
                .commit(WorkspaceIntent::DismissAnnouncement { id: id.into() })
                .unwrap();
        }
    }
    let data = DataStore::initialize_dir(directory.clone()).unwrap().0;
    // Closed on this device and still closed after reopening; the alert that
    // may not be closed refused the close and still shows.
    assert_eq!(ids(&view_at(&data, now)), ["older", "fixed"]);
    // A later file that makes the closed alert unclosable brings it back.
    data.write(None, |transaction| store(transaction, &[alert("newer", 1, until, false)]))
        .unwrap();
    assert_eq!(ids(&view_at(&data, now)), ["newer"]);
    assert!(view_at(&data, until).items.is_empty());
    data.write(None, |transaction| store(transaction, &[]))
        .unwrap();
    assert!(view_at(&data, now).items.is_empty());
    drop(data);
}
