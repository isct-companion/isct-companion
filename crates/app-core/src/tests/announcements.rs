use super::*;
use crate::{
    data::DataStore,
    workspace::{WorkspaceIntent, WorkspaceMutation, WorkspaceService},
};
use chrono::Duration;

#[test]
fn answering_preserves_the_banner_and_survives_reopen_until_the_feed_or_time_removes_it() {
    let directory =
        std::env::temp_dir().join(format!("isct-announcements-{}", uuid::Uuid::new_v4()));
    let now = crate::clock::now();
    let until = now + Duration::minutes(5);
    // Exercise the domain with records in storage. Publication schema checks
    // belong to the Isct-Data feed.
    let notice = |id: &str, minutes_ago| Announcement {
        id: id.into(),
        title: Text {
            en: id.into(),
            ja: None,
            zh: None,
        },
        body: Text {
            en: id.into(),
            ja: None,
            zh: None,
        },
        level: AnnouncementLevel::Info,
        starts_at: (now - Duration::minutes(minutes_ago)).fixed_offset(),
        expires_at: until.fixed_offset(),
        platforms: None,
        min_app_version: None,
        max_app_version: None,
        link: None,
    };
    let view_at = |data: &DataStore, at| {
        let fields = crate::workspace_changes::loaded_fields([
            crate::workspace_changes::WorkspaceChange::Announcements,
        ]);
        let (workspace, school, _) = data.view(&fields).unwrap();
        view(
            &school.announcements,
            &workspace,
            &school.answered_announcements,
            at,
        )
    };
    {
        let data = DataStore::initialize_dir(directory.clone()).unwrap().0;
        data.write(None, |transaction| {
            store(transaction, &[notice("older", 2), notice("newer", 1)])
        })
        .unwrap();
        let workspace = WorkspaceService::new(data.clone());
        assert_eq!(view_at(&data, now).pending[0].id, "newer");
        workspace
            .mutate_commit(WorkspaceMutation {
                expected_revision: workspace.revision().unwrap(),
                intent: WorkspaceIntent::AnswerAnnouncement { id: "newer".into() },
            })
            .unwrap();
    }
    let data = DataStore::initialize_dir(directory.clone()).unwrap().0;
    let reopened = view_at(&data, now);
    assert_eq!(
        reopened
            .active
            .into_iter()
            .map(|item| item.id)
            .collect::<Vec<_>>(),
        ["newer", "older"]
    );
    assert_eq!(reopened.pending[0].id, "older");
    assert!(view_at(&data, until).active.is_empty());
    assert!(view_at(&data, until).pending.is_empty());
    data.write(None, |transaction| store(transaction, &[]))
        .unwrap();
    assert!(view_at(&data, now).active.is_empty());
    assert!(view_at(&data, now).pending.is_empty());
    drop(data);
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn the_text_follows_the_app_language_and_falls_back_to_english() {
    let now = crate::clock::now();
    let text = |en: &str, ja: Option<&str>, zh: Option<&str>| Text {
        en: en.into(),
        ja: ja.map(Into::into),
        zh: zh.map(Into::into),
    };
    let notice = [Announcement {
        id: "notice".into(),
        level: AnnouncementLevel::Info,
        starts_at: (now - Duration::hours(1)).fixed_offset(),
        expires_at: (now + Duration::hours(1)).fixed_offset(),
        title: text("Notice", Some(" "), Some("通知")),
        body: text("Body", None, Some("正文")),
        platforms: None,
        min_app_version: None,
        max_app_version: None,
        link: Some(Link {
            url: "https://www.isct.ac.jp/".into(),
            label: text("Details", Some("詳細"), None),
        }),
    }];
    let shown = |locale: &str| {
        let workspace =
            serde_json::json!({"settings": {"locale": locale, "contentLanguage": "ja"}});
        let item = view(&notice, &workspace, &[], now).active.remove(0);
        (item.title, item.body, item.link.unwrap().label)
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
