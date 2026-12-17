use super::*;

#[test]
fn bounded_log_reads_report_gaps_and_do_not_export_secrets() {
    let mut buffer = Buffer::default();
    buffer.push("ERROR", "auth", "https://example.org/?access_token=private&code=123456 password=hidden Authorization: Bearer private-token");
    let first = buffer.snapshot(None, CAPACITY);
    assert_eq!(first.cursor, 1);
    let text = &first.entries[0].message;
    for secret in ["private", "123456", "hidden", "private-token"] {
        assert!(!text.contains(secret), "{text}");
    }
    assert!(text.contains("[redacted]"));
    buffer.push("WARN", "sync", "first line\nsecond line");
    let export = buffer.export("IsctCompanion 1.0.0", "2026-10-20T00:00:00Z");
    assert!(
        export.starts_with("IsctCompanion 1.0.0\nExported 2026-10-20T00:00:00Z · 2 entries\n\n")
    );
    assert!(export.contains(" ERROR [auth] https://example.org/?access_token=[redacted]"));
    assert!(
        export.ends_with(" WARN [sync] first line\n    second line\n"),
        "{export}"
    );
    for secret in ["private", "123456", "hidden", "private-token"] {
        assert!(!export.contains(secret), "{export}");
    }
    for _ in 0..CAPACITY + 3 {
        buffer.push("INFO", "sync", "saved");
    }
    let all = buffer.snapshot(None, CAPACITY);
    assert_eq!(all.entries.len(), CAPACITY);
    let tail = buffer.snapshot(None, 1);
    assert_eq!(tail.entries.len(), 1);
    assert_eq!(tail.entries[0].id, all.cursor);
    let page = buffer.snapshot(Some(0), 1);
    assert!(page.dropped);
    assert_eq!(page.entries.len(), 1);
    assert_eq!(page.entries[0].id, all.entries[0].id);
    let rest = buffer.snapshot(Some(page.cursor), CAPACITY);
    assert!(!rest.dropped);
    assert_eq!(rest.entries.len(), CAPACITY - 1);
    assert_eq!(rest.entries[0].id, all.entries[1].id);
    let caught_up = buffer.snapshot(Some(rest.cursor), 1);
    assert!(caught_up.entries.is_empty());
    buffer.push("ERROR", "app", &"x".repeat(MESSAGE_LIMIT * 2));
    let last = buffer.snapshot(Some(caught_up.cursor), 1);
    assert!(!last.dropped);
    assert_eq!(last.entries.len(), 1);
    assert_eq!(last.entries[0].message.len(), MESSAGE_LIMIT);
    assert_eq!(last.entries[0].id, all.cursor + 1);
}

/// 1.2.x renamed `isct_core` to `app_core` while the logger still kept only
/// `isct*` targets, and every Core `log::warn!` silently left the export.
#[test]
fn logger_keeps_this_projects_crates_and_drops_dependencies() {
    use log::Log;
    let kept = |target: &str, level: log::Level| {
        AppLogger.enabled(&log::Metadata::builder().target(target).level(level).build())
    };
    assert!(kept(module_path!(), log::Level::Warn));
    assert!(kept("app_core::net::moodle", log::Level::Info));
    assert!(kept(
        "isct_companion_lib::school_webview2",
        log::Level::Error
    ));
    assert!(!kept("app_core::net::moodle", log::Level::Debug));
    assert!(!kept("reqwest::connect", log::Level::Warn));
    assert!(!kept("app_core_extra::x", log::Level::Warn));
}
