use super::*;
use app_rules::schedule::reminders::NotificationPriority;

struct NoopSink;

impl NotificationSink for NoopSink {
    fn deliver<'a>(
        &'a self,
        _item: NotificationItem,
    ) -> Pin<Box<dyn Future<Output = Result<(), NotificationSinkError>> + Send + 'a>> {
        Box::pin(async { Ok(()) })
    }
}

struct FailingSink;

impl NotificationSink for FailingSink {
    fn deliver<'a>(
        &'a self,
        _item: NotificationItem,
    ) -> Pin<Box<dyn Future<Output = Result<(), NotificationSinkError>> + Send + 'a>> {
        Box::pin(async { Err(NotificationSinkError::Delivery("offline".into())) })
    }
}

#[test]
fn fired_log_is_durable_and_prunes_old_entries() {
    let root = app_local::test_support::made_folder("isct-reminders");
    let path = root.join("fired.json");
    let now = DateTime::parse_from_rfc3339("2026-04-13T08:40:00+09:00").unwrap();
    std::fs::write(&path, br#"{"old":0}"#).unwrap();
    assert!(claim_fired(&path, "class:one", now).unwrap());
    assert!(!claim_fired(&path, "class:one", now).unwrap());
    let stored: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert!(stored.get("old").is_none());
    assert!(stored.get("class:one").is_some());
}

#[tokio::test(start_paused = true)]
async fn failed_delivery_rolls_back_claim_and_can_retry_after_next_wake() {
    let root = app_local::test_support::made_folder("isct-reminders-retry");
    let path = root.join("fired.json");
    let now = DateTime::parse_from_rfc3339("2026-04-13T08:40:00+09:00").unwrap();
    let item = NotificationItem {
        key: "assignment:one".into(),
        at: now.to_rfc3339(),
        title: "Due".into(),
        body: "Soon".into(),
        deep_link: "/courses/one".into(),
        priority: NotificationPriority::Deadline,
    };
    let result = deliver_items(path.clone(), Arc::new(FailingSink), vec![item.clone()], now).await;
    assert!(matches!(result, Err(ReminderError::Delivery(_))));
    assert!(!read_fired(&path).unwrap().contains_key(&item.key));

    tokio::time::advance(std::time::Duration::from_secs(30)).await;
    assert!(
        deliver_items(path.clone(), Arc::new(NoopSink), vec![item.clone()], now,)
            .await
            .unwrap()
    );
    assert!(read_fired(&path).unwrap().contains_key(&item.key));
}

#[tokio::test]
async fn reminder_service_opens_current_history_on_its_first_pass_and_stops_after_shutdown() {
    let root = app_local::test_support::made_folder("isct-reminder-service");
    let store = app_local::store::DataStore::initialize_dir(root.clone())
        .unwrap()
        .0;
    let path = store.paths().local(REMINDER_LOG);
    let service = ReminderService::new(store);
    let now = DateTime::parse_from_rfc3339("2026-04-13T08:40:00+09:00").unwrap();
    assert!(!path.exists());
    assert!(!service.deliver_due(Arc::new(NoopSink), now).await.unwrap());
    assert!(path.is_file());
    service.shutdown().await;
    assert!(matches!(
        service.deliver_due(Arc::new(NoopSink), now).await,
        Err(ReminderError::Task(
            app_infra::tasks::RuntimeTaskError::Stopped
        ))
    ));
    drop(service);
}
