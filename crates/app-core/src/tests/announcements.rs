use super::*;
use crate::{
    data::DataStore,
    workspace::{WorkspaceIntent, WorkspaceService},
};
use chrono::Duration;

fn text(en: &str) -> Text {
    Text {
        en: en.into(),
        ja: None,
        zh: None,
    }
}

/// An alert active from `minutes_ago` until `until`.
fn alert(id: &str, minutes_ago: i64, until: DateTime<Utc>, closable: bool) -> Announcement {
    Announcement {
        id: id.into(),
        severity: AnnouncementSeverity::Info,
        starts_at: (crate::clock::now() - Duration::minutes(minutes_ago)).fixed_offset(),
        ends_at: until.fixed_offset(),
        title: text(id),
        body: text(id),
        closable,
        action: None,
        platforms: None,
        min_app_version: None,
        max_app_version: None,
    }
}

fn ids(view: &AnnouncementsView) -> Vec<&str> {
    view.items.iter().map(|item| item.id.as_str()).collect()
}

#[test]
fn a_closed_alert_stays_closed_across_reopen_and_one_that_may_not_be_closed_stays() {
    let directory =
        std::env::temp_dir().join(format!("isct-announcements-{}", uuid::Uuid::new_v4()));
    let now = crate::clock::now();
    let until = now + Duration::minutes(5);
    // Exercise the domain with records in storage. Publication schema checks
    // belong to isct-data-ops and the Isct-Data feed.
    let view_at = |data: &DataStore, at| {
        let fields = crate::workspace_changes::loaded_fields([
            crate::workspace_changes::WorkspaceChange::Announcements,
        ]);
        let (workspace, school, _) = data.view(&fields).unwrap();
        view(
            &school.announcements,
            &workspace,
            &school.dismissed_announcements,
            at,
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
                .mutate_commit(WorkspaceIntent::DismissAnnouncement { id: id.into() })
                .unwrap();
        }
    }
    let data = DataStore::initialize_dir(directory.clone()).unwrap().0;
    // Closed on this device and still closed after reopening; the alert that
    // may not be closed refused the close and still shows.
    assert_eq!(ids(&view_at(&data, now)), ["older", "fixed"]);
    // A later file that makes the closed alert unclosable brings it back.
    data.write(None, |transaction| {
        store(transaction, &[alert("newer", 1, until, false)])
    })
    .unwrap();
    assert_eq!(ids(&view_at(&data, now)), ["newer"]);
    assert!(view_at(&data, until).items.is_empty());
    data.write(None, |transaction| store(transaction, &[]))
        .unwrap();
    assert!(view_at(&data, now).items.is_empty());
    drop(data);
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn alerts_show_most_severe_first_in_the_app_language() {
    let now = crate::clock::now();
    let words = |en: &str, ja: Option<&str>, zh: Option<&str>| Text {
        en: en.into(),
        ja: ja.map(Into::into),
        zh: zh.map(Into::into),
    };
    let mut critical = alert("critical", 2, now + Duration::hours(1), false);
    critical.severity = AnnouncementSeverity::Critical;
    let mut notice = alert("notice", 1, now + Duration::hours(1), true);
    notice.title = words("Notice", Some(" "), Some("通知"));
    notice.body = words("Body", None, Some("正文"));
    notice.action = Some(Link {
        url: "https://www.isct.ac.jp/".into(),
        label: words("Details", Some("詳細"), None),
    });
    let alerts = [notice, critical];
    let shown = |locale: &str| {
        let workspace =
            serde_json::json!({"settings": {"locale": locale, "contentLanguage": "ja"}});
        let view = view(&alerts, &workspace, &[], now);
        assert_eq!(ids(&view), ["critical", "notice"]);
        let item = view.items.into_iter().nth(1).unwrap();
        (item.title, item.body, item.action.unwrap().label)
    };
    // Chinese where written; Japanese is blank and the body and label have none: English.
    assert_eq!(
        shown("zh"),
        ("通知".into(), "正文".into(), "Details".into())
    );
    assert_eq!(shown("ja"), ("Notice".into(), "Body".into(), "詳細".into()));
    // The school-content language does not choose: an English app reads English.
    assert_eq!(
        shown("en"),
        ("Notice".into(), "Body".into(), "Details".into())
    );
}

#[test]
fn format_two_says_whether_an_alert_closes_and_format_one_reads_as_closable() {
    let current = r#"{"formatVersion": 2, "announcements": [{
        "id": "maintenance", "severity": "critical",
        "startsAt": "2026-12-01T09:00:00+09:00", "endsAt": "2026-12-08T09:00:00+09:00",
        "title": {"en": "Maintenance", "ja": "メンテナンス"},
        "body": {"en": "Body", "ja": "本文"},
        "closable": false,
        "action": {"url": "https://www.isct.ac.jp/", "label": {"en": "Details"}}
    }]}"#;
    let parsed = parse(current, Format::Current).unwrap();
    assert_eq!(parsed[0].severity, AnnouncementSeverity::Critical);
    assert!(!parsed[0].closable);
    assert!(parsed[0].action.is_some());
    // Closing is the publisher's choice: a format 2 alert must say it.
    assert!(parse(
        &current.replace(r#""closable": false,"#, ""),
        Format::Current
    )
    .is_err());
    // Each format is read only from its own file.
    assert!(parse(current, Format::Legacy).is_err());
    assert!(parse(
        &current.replace(r#""formatVersion": 2"#, r#""formatVersion": 3"#),
        Format::Current
    )
    .is_err());
    // A link to another site is dropped, not followed.
    let elsewhere = parse(
        &current.replace("https://www.isct.ac.jp/", "https://isct.ac.jp.example.com/"),
        Format::Current,
    )
    .unwrap();
    assert!(elsewhere[0].action.is_none());

    let legacy = r#"{"formatVersion": 1, "announcements": [{
        "id": "notice", "level": "important",
        "startsAt": "2026-12-01T09:00:00+09:00", "expiresAt": "2026-12-08T09:00:00+09:00",
        "title": {"en": "Notice"}, "body": {"en": "Body"},
        "link": {"url": "https://isctcomp.app/", "label": {"en": "Details"}}
    }]}"#;
    let upgraded = parse(legacy, Format::Legacy).unwrap();
    assert_eq!(upgraded[0].severity, AnnouncementSeverity::Warning);
    assert!(upgraded[0].closable);
    assert_eq!(
        upgraded[0].ends_at.to_rfc3339(),
        "2026-12-08T09:00:00+09:00"
    );
    assert_eq!(
        upgraded[0].action.as_ref().map(|link| link.url.as_str()),
        Some("https://isctcomp.app/")
    );
}

#[test]
fn a_validator_is_sent_only_to_the_file_it_came_from() {
    let kept = validator(Format::Legacy, "\"abc\"");
    assert_eq!(etag_for(Some(&kept), Format::Legacy), Some("\"abc\""));
    assert_eq!(etag_for(Some(&kept), Format::Current), None);
    // A validator from before format 2 names no file and is sent nowhere.
    assert_eq!(etag_for(Some("\"abc\""), Format::Legacy), None);
}

/// The demo's network gate lets `HOST` through: both formats must be read
/// from it, or the demo shows no announcements.
#[test]
fn both_formats_are_read_from_the_announcement_host() {
    for url in [URL, LEGACY_URL] {
        let url = reqwest::Url::parse(url).unwrap();
        assert_eq!(url.scheme(), "https");
        assert_eq!(url.host_str(), Some(HOST));
    }
}
