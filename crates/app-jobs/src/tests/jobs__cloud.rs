use super::history::history;
use super::journal::version;
use super::queue::queue_due;
use super::*;
use app_infra::tasks::RuntimeTaskError;
use app_local::store::{DataStore, WorkspaceChangeSource};
use app_rules::workspace::backup::BACKUP_SCHEMA_VERSION;
use serde_json::json;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tokio::sync::Notify;

fn document(revision: u64) -> Value {
    json!({"tables":{"personal_events":[{"id":"plan","rev":revision}]}})
}

fn journal() -> Journal {
    Journal {
        state: SyncState {
            providers: vec![ProviderState {
                provider: CloudProvider::GoogleDrive,
                enabled: true,
                last_synced_at: None,
                failure: None,
                synced_version: None,
                blocked: None,
            }],
            ..SyncState::default()
        },
        ..Journal::default()
    }
}

#[test]
fn manual_is_quiet_auto_queues_each_save_and_pull_does_not_echo() {
    let mut journal = journal();
    journal.observe(document(1), true).unwrap();
    assert!(journal.jobs.is_empty());
    journal.state.automatic = true;
    journal.observe(document(2), true).unwrap();
    journal.observe(document(3), true).unwrap();
    journal.observe(document(3), true).unwrap();
    assert_eq!(journal.jobs.len(), 2);
    journal.observe(document(4), false).unwrap();
    assert_eq!(journal.jobs.len(), 2);
    assert_eq!(journal.state.local_version, version(&document(4)).unwrap());
    let now = app_infra::clock::now();
    // An upload in the last minute no longer holds this edit back.
    journal.state.providers[0].last_synced_at = Some(now.to_rfc3339());
    assert_eq!(queue_due(&journal, now), Some(now));
}

/// The restore list shows one row per version however many clouds hold it,
/// names the device and exposes every recovery point the providers kept.
#[test]
fn history_lists_each_version_once_with_its_device_newest_first() {
    let (drive, icloud) = (CloudProvider::GoogleDrive, CloudProvider::Icloud);
    let (mac, pixel, ipad) = ("macos · d1cb098e", "Pixel 8", "Study iPad");
    let versions = [
        ("drive:3", drive, "2026-10-29T08:00:00Z", pixel, "b"),
        ("icloud:7", icloud, "2026-10-30T11:00:00Z", mac, "a"),
        ("drive:4", drive, "2026-10-30T11:00:00Z", mac, "a"),
        ("icloud:6", icloud, "2026-10-29T20:00:00Z", ipad, "c"),
        ("icloud:5", icloud, "2026-10-29T07:00:00Z", ipad, "d"),
        // Older than four weeks.
        ("icloud:1", icloud, "2026-09-01T00:00:00Z", ipad, "e"),
    ]
    .map(|(id, provider, saved_at, device, version)| CloudVersion {
        id: id.into(),
        provider,
        saved_at: saved_at.into(),
        device: device.into(),
        version: version.into(),
    });
    let rows = history(&versions)
        .into_iter()
        .map(|entry| (entry.id, entry.device, entry.providers))
        .collect::<Vec<_>>();
    assert_eq!(
        rows,
        [
            ("icloud:7".into(), "Mac".into(), vec![icloud, drive]),
            ("icloud:6".into(), ipad.into(), vec![icloud]),
            ("drive:3".into(), pixel.into(), vec![drive]),
            ("icloud:5".into(), ipad.into(), vec![icloud]),
            ("icloud:1".into(), ipad.into(), vec![icloud]),
        ]
    );
    // Each provider retains independently. Their union can exceed twenty.
    let mut many = versions.to_vec();
    for n in 0..20 {
        let (key, provider) = if n % 2 == 0 {
            ("drive", drive)
        } else {
            ("icloud", icloud)
        };
        many.push(CloudVersion {
            id: format!("{key}:{}", n + 10),
            provider,
            version: format!("v{n}"),
            saved_at: format!("2026-10-30T10:{n:02}:00Z"),
            ..versions[0].clone()
        });
    }
    let recent = history(&many);
    assert_eq!(recent.len(), 25);
    assert_eq!(recent[0].providers, [icloud, drive]);
    assert_eq!(recent.last().unwrap().id, "icloud:1");
}

#[test]
fn queue_retains_changes_and_restart_recovers_running_delivery() {
    let mut journal = journal();
    journal.enqueue(document(1), Direction::Upload).unwrap();
    journal.enqueue(document(2), Direction::Upload).unwrap();
    journal.enqueue(document(2), Direction::Upload).unwrap();
    assert_eq!(journal.jobs.len(), 2);
    let id = journal.jobs[0].task.id.clone();
    journal.jobs[0].task.deliveries[0].status = DeliveryStatus::Running;
    let mut restored: Journal =
        serde_json::from_str(&serde_json::to_string(&journal).unwrap()).unwrap();
    restored.recover();
    assert_eq!(restored.jobs[0].task.id, id);
    assert_eq!(
        restored.jobs[0].task.deliveries[0].status,
        DeliveryStatus::Pending
    );
    assert_eq!(restored.jobs[0].document, document(1));
}

#[test]
fn pull_deliveries_remain_explicit_and_provider_acknowledgements_independent() {
    let mut journal = journal();
    let mut second = journal.state.providers[0].clone();
    second.provider = CloudProvider::Icloud;
    journal.state.providers.push(second);
    journal.state.providers[0].synced_version = Some(version(&document(1)).unwrap());
    journal.enqueue(document(1), Direction::Upload).unwrap();
    assert_eq!(journal.jobs[0].task.deliveries.len(), 1);
    assert_eq!(
        journal.jobs[0].task.deliveries[0].provider,
        CloudProvider::Icloud
    );
    journal.enqueue(document(1), Direction::Pull).unwrap();
    assert_eq!(journal.jobs[1].task.deliveries.len(), 2);
    assert!(!journal.state.automatic);
    journal.jobs[0].task.deliveries[0].status = DeliveryStatus::Completed;
    let receipt = journal.jobs[0].clone();
    journal.enqueue(document(2), Direction::Upload).unwrap();
    journal.enqueue(document(3), Direction::Upload).unwrap();
    journal.coalesce_uploads().unwrap();
    assert!(
        journal.jobs[0] == receipt,
        "completed provider acknowledgements must not be rewritten by coalescing"
    );
    assert_eq!(
        journal
            .jobs
            .iter()
            .filter(|job| job.task.direction == Direction::Pull)
            .count(),
        1
    );
    let upload = journal
        .jobs
        .iter()
        .find(|job| {
            job.task.direction == Direction::Upload
                && job
                    .task
                    .deliveries
                    .iter()
                    .any(|d| d.status == DeliveryStatus::Pending)
        })
        .unwrap();
    assert_eq!(upload.task.deliveries.len(), 2);
    assert_eq!(upload.task.version, version(&document(3)).unwrap());
}

#[test]
fn unsupported_provider_deliveries_do_not_replay_and_supported_provider_can_return() {
    let journal_file = temporary("provider-build").join("cloud.sqlite");
    std::fs::create_dir_all(journal_file.parent().unwrap()).unwrap();
    let providers = [CloudProvider::GoogleDrive, CloudProvider::Icloud];
    let store = JournalStore::open(journal_file.clone(), &providers, &providers).unwrap();
    store
        .change(|journal| journal.enqueue(document(1), Direction::Upload))
        .unwrap();
    // The person turned iCloud off after it had synced once.
    let synced = "2026-10-20T09:00:00+00:00".to_string();
    store
        .change(|journal| {
            let icloud = journal
                .state
                .providers
                .iter_mut()
                .find(|row| row.provider == CloudProvider::Icloud)
                .unwrap();
            icloud.enabled = false;
            icloud.last_synced_at = Some(synced.clone());
            journal.state.versions.push(CloudVersion {
                id: "icloud:1".into(),
                provider: CloudProvider::Icloud,
                saved_at: synced.clone(),
                device: "mac".into(),
                version: version(&document(1)).unwrap(),
            });
            Ok(())
        })
        .unwrap();
    drop(store);
    let debug =
        JournalStore::open(journal_file.clone(), &[CloudProvider::GoogleDrive], &[]).unwrap();
    let state = debug.read(Journal::public_state).unwrap();
    assert_eq!(state.providers.len(), 1);
    assert!(state.versions.is_empty());
    assert_eq!(state.tasks[0].deliveries.len(), 1);
    assert_eq!(
        state.tasks[0].deliveries[0].provider,
        CloudProvider::GoogleDrive
    );
    drop(debug);
    let release = JournalStore::open(journal_file.clone(), &providers, &providers).unwrap();
    let state = release.read(Journal::public_state).unwrap();
    let icloud = state
        .providers
        .iter()
        .find(|provider| provider.provider == CloudProvider::Icloud)
        .unwrap();
    assert!(
        !icloud.enabled,
        "a build without iCloud must not turn it back on for the build with it"
    );
    assert_eq!(icloud.last_synced_at, Some(synced));
    assert_eq!(state.versions.len(), 1);
    assert_eq!(state.tasks[0].deliveries.len(), 1);
    drop(release);
    // A provider no journal has seen still starts with its default.
    let _ = std::fs::remove_dir_all(journal_file.parent().unwrap());
    std::fs::create_dir_all(journal_file.parent().unwrap()).unwrap();
    let fresh = JournalStore::open(journal_file, &providers, &[]).unwrap();
    assert!(fresh
        .read(Journal::public_state)
        .unwrap()
        .providers
        .iter()
        .any(|provider| provider.provider == CloudProvider::Icloud && provider.enabled));
}

#[test]
fn failed_sqlite_commit_does_not_change_memory() {
    let sqlite = temporary("journal-rollback").join("cloud.sqlite");
    std::fs::create_dir_all(sqlite.parent().unwrap()).unwrap();
    let store = JournalStore::open(
        sqlite.clone(),
        &[CloudProvider::GoogleDrive],
        &[CloudProvider::GoogleDrive],
    )
    .unwrap();
    std::fs::remove_file(&sqlite).unwrap();
    std::fs::create_dir(&sqlite).unwrap();
    assert!(matches!(
        store.change(|journal| {
            journal.state.automatic = true;
            Ok(())
        }),
        Err(CloudSyncError::Storage(_))
    ));
    assert!(!store.read(|journal| journal.state.automatic).unwrap());
}

#[derive(Default)]
struct FakeTransport {
    remote: Mutex<Option<Value>>,
    fail_push: AtomicBool,
    fail_versions: AtomicBool,
    pushes: AtomicUsize,
    reads: AtomicUsize,
    started: Notify,
    release: Notify,
    block_push: AtomicBool,
    panic_push: AtomicBool,
}

/// A request the network failed.
fn unreachable_cloud<T>(message: &str) -> Result<T, CloudSyncError> {
    Err(CloudSyncError::Document(document::DocumentError::failed(
        app_rules::error::ErrorCode::Network,
        message,
    )))
}

impl CloudTransport for FakeTransport {
    fn disconnect(&self, _provider: CloudProvider) -> Result<(), CloudSyncError> {
        Ok(())
    }

    fn read_workspace<'a>(&'a self, _provider: CloudProvider) -> CloudFuture<'a, Option<Value>> {
        Box::pin(async move {
            self.reads.fetch_add(1, Ordering::SeqCst);
            Ok(self.remote.lock().unwrap().clone())
        })
    }

    fn merge_and_push<'a>(
        &'a self,
        _provider: CloudProvider,
        document: &'a Value,
        _device: &'a str,
        _kind: UploadKind,
    ) -> CloudFuture<'a, Value> {
        Box::pin(async move {
            self.pushes.fetch_add(1, Ordering::SeqCst);
            self.started.notify_one();
            if self.block_push.load(Ordering::SeqCst) {
                self.release.notified().await;
            }
            assert!(
                !self.panic_push.swap(false, Ordering::SeqCst),
                "fake provider panic"
            );
            if self.fail_push.swap(false, Ordering::SeqCst) {
                return unreachable_cloud("offline");
            }
            self.remote.lock().unwrap().replace(document.clone());
            Ok(document.clone())
        })
    }

    fn versions<'a>(&'a self, _provider: CloudProvider) -> CloudFuture<'a, Vec<CloudVersion>> {
        Box::pin(async move {
            if self.fail_versions.swap(false, Ordering::SeqCst) {
                return unreachable_cloud("history unavailable");
            }
            Ok(Vec::new())
        })
    }

    fn restore_documents<'a>(
        &'a self,
        _provider: CloudProvider,
        _revision: u64,
    ) -> CloudFuture<'a, (Value, Value)> {
        Box::pin(async { unreachable_cloud("version missing") })
    }
}

#[derive(Default)]
struct FakeObserver {
    states: Mutex<Vec<SyncState>>,
    workspaces: Mutex<Vec<WorkspaceChangeSource>>,
    broken: AtomicBool,
}

impl FakeObserver {
    fn emit(&self, state: SyncState) {
        if self.broken.load(Ordering::SeqCst) {
            return;
        }
        self.states.lock().unwrap().push(state);
    }
}

impl app_local::store::CommitObserver for FakeObserver {
    fn committed(
        &self,
        source: WorkspaceChangeSource,
        _seq: u64,
        _tables: &std::collections::BTreeSet<String>,
    ) {
        self.workspaces.lock().unwrap().push(source);
    }
}

/// Every provider's workspace envelope in memory, behind the real
/// `DocumentCloud` merge-and-push loop, so devices with different provider
/// sets can share clouds the way real ones do.
#[derive(Default)]
struct MemoryClouds(Mutex<std::collections::HashMap<CloudProvider, document::CloudWorkspaceFile>>);

impl document::WorkspaceTransport for MemoryClouds {
    fn read<'a>(
        &'a self,
        provider: CloudProvider,
    ) -> document::DocumentFuture<'a, Option<document::CloudWorkspaceFile>> {
        // Read back as a provider's bytes are, so the envelope checks run.
        Box::pin(async move {
            let stored = self.0.lock().unwrap().get(&provider).cloned();
            stored
                .map(|file| document::parse_cloud_workspace(&serde_json::to_vec(&file).unwrap()))
                .transpose()
        })
    }

    fn write<'a>(
        &'a self,
        provider: CloudProvider,
        file: &'a document::CloudWorkspaceFile,
        expected: Option<&'a document::CloudWorkspaceFile>,
    ) -> document::DocumentFuture<'a, ()> {
        Box::pin(async move {
            let mut clouds = self.0.lock().unwrap();
            if clouds.get(&provider).map(|file| file.revision) != expected.map(|old| old.revision) {
                return Err(document::DocumentError::Conflict);
            }
            clouds.insert(provider, file.clone());
            Ok(())
        })
    }

    fn disconnect(&self, _provider: CloudProvider) -> Result<(), document::DocumentError> {
        Ok(())
    }
}

impl MemoryClouds {
    fn document(&self, provider: CloudProvider) -> Value {
        self.0.lock().unwrap()[&provider].document.clone()
    }

    fn titles(&self, provider: CloudProvider) -> Vec<String> {
        titles(
            self.document(provider)["tables"]["personal_events"]
                .as_array()
                .unwrap(),
        )
    }
}

fn titles(rows: &[Value]) -> Vec<String> {
    let mut titles = rows
        .iter()
        .filter(|row| row["deletedAt"].is_null())
        .map(|row| row["title"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    titles.sort();
    titles
}

struct Fixture {
    root: PathBuf,
    store: DataStore,
    sync: CloudSync,
    transport: Arc<FakeTransport>,
    /// Replaces `transport` for devices on shared `MemoryClouds`.
    clouds: Option<Arc<dyn CloudTransport>>,
    observer: Arc<FakeObserver>,
    backup: BackupService,
}

impl Fixture {
    fn new(name: &str) -> Self {
        Self::with(name, &[CloudProvider::GoogleDrive], None)
    }

    /// A device with these providers on, sharing `clouds` with other devices.
    fn on(name: &str, providers: &[CloudProvider], clouds: &Arc<MemoryClouds>) -> Self {
        let transport = document::DocumentCloud::new(MemoryCloudsRef(clouds.clone()), None);
        Self::with(name, providers, Some(Arc::new(transport)))
    }

    fn with(
        name: &str,
        providers: &[CloudProvider],
        clouds: Option<Arc<dyn CloudTransport>>,
    ) -> Self {
        let root = temporary(name);
        std::fs::create_dir_all(&root).unwrap();
        let store = DataStore::initialize_dir(root.clone()).unwrap().0;
        let observer = Arc::new(FakeObserver::default());
        store.observe(observer.clone());
        let backup = BackupService::new(store.clone());
        let sync = CloudSync::new(root.join("cloud.sqlite"), providers, providers).unwrap();
        Self {
            root,
            store,
            sync,
            transport: Arc::new(FakeTransport::default()),
            clouds,
            observer,
            backup,
        }
    }

    fn services(&self) -> CloudServices {
        CloudServices {
            backup: self.backup.clone(),
            transport: self
                .clouds
                .clone()
                .unwrap_or_else(|| self.transport.clone()),
            events: {
                let observer = self.observer.clone();
                Arc::new(move |state| observer.emit(state))
            },
        }
    }

    fn add_event(&self, title: &str) {
        self.store
            .put_user_record(
                "personal_events",
                json!({
                    "kind":"event", "termId":"2026-3Q", "title":title, "room":"",
                    "days":[1], "startTime":"10:00", "endTime":"11:00"
                }),
            )
            .unwrap();
    }

    fn titles(&self) -> Vec<String> {
        titles(&self.store.user_rows("personal_events").unwrap())
    }

    fn pushes(&self) -> usize {
        self.transport.pushes.load(Ordering::SeqCst)
    }

    fn reads(&self) -> usize {
        self.transport.reads.load(Ordering::SeqCst)
    }

    /// The person's own sync.
    async fn sync(&self, direction: Direction) -> SyncState {
        self.sync.sync(self.services(), direction).await.unwrap()
    }

    /// The app coming to the front.
    async fn resume(&self) -> SyncState {
        self.sync.resume(self.services()).await.unwrap()
    }

    async fn changed(&self) {
        self.sync.changed(self.services()).await.unwrap();
    }

    /// The app started again on the journal it left.
    async fn restart(&mut self) {
        self.sync.shutdown().await;
        let providers = [CloudProvider::GoogleDrive];
        self.sync = CloudSync::new(self.root.join("cloud.sqlite"), &providers, &providers).unwrap();
    }

    fn journal(&self, edit: impl FnOnce(&mut Journal)) {
        self.sync
            .0
            .journal
            .change(|journal| {
                edit(journal);
                Ok(())
            })
            .unwrap();
    }

    fn automatic(&self) {
        self.journal(|journal| journal.state.automatic = true);
    }

    fn age_remote_check(&self, hours: i64) {
        self.sync.0.remote_check.lock().unwrap().last =
            Some(app_infra::clock::now() - chrono::Duration::hours(hours));
    }
}

/// `DocumentCloud` owns its transport; devices share the clouds through this.
struct MemoryCloudsRef(Arc<MemoryClouds>);

impl document::WorkspaceTransport for MemoryCloudsRef {
    fn read<'a>(
        &'a self,
        provider: CloudProvider,
    ) -> document::DocumentFuture<'a, Option<document::CloudWorkspaceFile>> {
        self.0.read(provider)
    }

    fn write<'a>(
        &'a self,
        provider: CloudProvider,
        file: &'a document::CloudWorkspaceFile,
        expected: Option<&'a document::CloudWorkspaceFile>,
    ) -> document::DocumentFuture<'a, ()> {
        self.0.write(provider, file, expected)
    }

    fn disconnect(&self, provider: CloudProvider) -> Result<(), document::DocumentError> {
        self.0.disconnect(provider)
    }
}

fn temporary(name: &str) -> PathBuf {
    app_local::test_support::folder(&format!("isct-cloud-sync-{name}"))
}

#[tokio::test]
async fn a_new_edit_restarts_the_quiet_period_without_delaying_queued_work() {
    let fixture = Fixture::new("quiet-period");
    let sync = &fixture.sync;
    sync.attach(fixture.services());
    sync.run_due().await.unwrap();
    sync.set_automatic(fixture.services(), true).await.unwrap();
    fixture.resume().await;
    assert_eq!(fixture.pushes(), 1);

    // One second left on the first save. The second gets a full quiet period.
    fixture.add_event("first");
    let now = app_infra::clock::now();
    *sync.0.capture_at.lock().unwrap() = Some(now + chrono::Duration::seconds(1));
    fixture.add_event("second");
    sync.request_capture();
    let due = sync.next_due().unwrap();
    assert!(due >= now + chrono::Duration::seconds(5));
    sync.run_due().await.unwrap();
    assert_eq!(fixture.pushes(), 1, "no partial save");

    // The capture queues the whole burst for immediate delivery.
    *sync.0.capture_at.lock().unwrap() = Some(app_infra::clock::now());
    sync.run_due().await.unwrap();
    assert!(sync.next_due().unwrap() <= app_infra::clock::now());
    sync.run_due().await.unwrap();
    assert_eq!(fixture.pushes(), 2);
    let remote = fixture.transport.remote.lock().unwrap().clone().unwrap();
    assert_eq!(
        titles(remote["tables"]["personal_events"].as_array().unwrap()),
        ["first", "second"]
    );

    fixture.add_event("queued");
    fixture.changed().await;
    // Consume the previous upload's notification before waiting for the next.
    fixture.transport.started.notified().await;
    fixture.transport.block_push.store(true, Ordering::SeqCst);
    let worker = sync.clone();
    let pass = tokio::spawn(async move { worker.run_due().await });
    fixture.transport.started.notified().await;
    fixture.add_event("during upload");
    sync.request_capture();
    let deadline = *sync.0.capture_at.lock().unwrap();
    fixture.transport.block_push.store(false, Ordering::SeqCst);
    fixture.transport.release.notify_one();
    pass.await.unwrap().unwrap();
    assert_eq!(
        sync.next_due(),
        deadline,
        "delivery must respect the quiet period"
    );
    *sync.0.capture_at.lock().unwrap() = Some(app_infra::clock::now());
    sync.run_due().await.unwrap();
    sync.run_due().await.unwrap();
    assert_eq!(fixture.pushes(), 4);
    assert!(sync.state().unwrap().uploaded);
    sync.shutdown().await;
}

#[tokio::test]
async fn automatic_saves_upload_without_waiting_and_coalesce_pending_changes_across_restart() {
    let mut fixture = Fixture::new("auto-saves");
    fixture
        .sync
        .set_automatic(fixture.services(), true)
        .await
        .unwrap();
    fixture.resume().await;
    assert_eq!(fixture.pushes(), 1);
    for (number, title) in ["first", "second"].into_iter().enumerate() {
        fixture.add_event(title);
        fixture.changed().await;
        fixture.resume().await;
        assert_eq!(fixture.pushes(), number + 2);
    }
    for title in ["third", "fourth"] {
        fixture.add_event(title);
        fixture.changed().await;
    }
    fixture.restart().await;
    fixture.resume().await;
    assert_eq!(
        fixture.pushes(),
        4,
        "a pending burst is one upload after restart"
    );
    assert_eq!(
        fixture.transport.remote.lock().unwrap().as_ref().unwrap()["tables"]["personal_events"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    let reads = fixture.reads();
    fixture.add_event("fifth");
    fixture.changed().await;
    fixture
        .sync
        .provider_result(
            fixture.services(),
            CloudProvider::GoogleDrive,
            false,
            Some(CoreFailure::new(
                app_rules::error::ErrorCode::DriveSignInRequired,
                "authorization unavailable",
            )),
        )
        .await
        .unwrap();
    fixture.resume().await;
    assert_eq!(
        fixture.reads(),
        reads,
        "disabled providers cannot trigger reconciliation reads"
    );
    fixture
        .sync
        .provider_result(fixture.services(), CloudProvider::GoogleDrive, true, None)
        .await
        .unwrap();
    fixture.resume().await;
    assert_eq!(fixture.pushes(), 5);
    let remote = fixture.transport.remote.lock().unwrap().clone().unwrap();
    assert_eq!(
        remote["tables"]["personal_events"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
    fixture.changed().await;
    let idle_reads = fixture.reads();
    fixture.resume().await;
    assert_eq!(fixture.reads(), idle_reads);
    assert_eq!(fixture.pushes(), 5, "unchanged content stays local");
    fixture.add_event("manual");
    fixture.changed().await;
    fixture.sync(Direction::Upload).await;
    assert_eq!(fixture.pushes(), 6);
    fixture.sync.shutdown().await;
}

/// A device that only reads (a phone opened to check the timetable) never
/// uploads, so without a launch pull it would never see the Mac's edits.
#[tokio::test]
async fn automatic_launch_pulls_other_devices_changes_once_and_manual_launch_does_not() {
    let mac = Fixture::new("launch-mac");
    let mut phone = Fixture::new("launch-phone");
    phone.transport = mac.transport.clone();
    phone.automatic();
    // No cloud copy yet: quiet.
    let state = phone.resume().await;
    assert!(state.providers[0].failure.is_none());

    mac.add_event("from mac");
    mac.sync(Direction::Upload).await;
    phone.resume().await;
    assert!(
        phone.store.user_rows("personal_events").unwrap().is_empty(),
        "only the first pass of a launch pulls"
    );

    phone.restart().await;
    let pushes = mac.pushes();
    phone.resume().await;
    assert_eq!(phone.store.user_rows("personal_events").unwrap().len(), 1);
    assert_eq!(
        mac.pushes(),
        pushes,
        "a pull that leaves this device level with the cloud uploads nothing"
    );

    let mut manual = Fixture::new("launch-manual");
    manual.transport = mac.transport.clone();
    manual.resume().await;
    assert!(manual
        .store
        .user_rows("personal_events")
        .unwrap()
        .is_empty());
    phone.sync.shutdown().await;
    mac.sync.shutdown().await;
    manual.sync.shutdown().await;
}

#[tokio::test]
async fn failed_delivery_is_durable_and_manual_retry_reuses_it() {
    let fixture = Fixture::new("retry");
    fixture.add_event("first");
    fixture.transport.fail_push.store(true, Ordering::SeqCst);

    let failed = fixture.sync(Direction::Upload).await;
    assert_eq!(fixture.pushes(), 1);
    assert_eq!(failed.tasks.len(), 1);
    assert_eq!(
        failed.tasks[0].deliveries[0].status,
        DeliveryStatus::Pending
    );
    assert_eq!(
        failed.tasks[0].deliveries[0]
            .failure
            .as_ref()
            .map(|failure| failure.code),
        Some(app_rules::error::ErrorCode::Network)
    );
    let task = failed.tasks[0].id.clone();
    fixture
        .sync
        .set_automatic(fixture.services(), true)
        .await
        .unwrap();
    for name in ["second", "third"] {
        fixture.add_event(name);
        fixture.changed().await;
    }
    let reads = fixture.reads();
    let waiting = fixture.resume().await;
    assert_eq!(fixture.reads(), reads);
    assert_eq!(
        fixture.pushes(),
        1,
        "new saves must not bypass the provider cooldown"
    );
    let pending = |direction| {
        waiting
            .tasks
            .iter()
            .filter(|task| task.direction == direction)
            .flat_map(|task| &task.deliveries)
            .filter(|delivery| delivery.status == DeliveryStatus::Pending)
            .collect::<Vec<_>>()
    };
    // Turning Auto on queues a remote check; it waits out the same cooldown.
    assert_eq!(pending(Direction::Pull).len(), 1);
    let pending = pending(Direction::Upload);
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].attempts, 1);
    assert_eq!(pending[0].retry_at, failed.tasks[0].deliveries[0].retry_at);
    let wake = fixture
        .sync
        .0
        .journal
        .read(|journal| queue_due(journal, app_infra::clock::now()))
        .unwrap()
        .unwrap();
    assert_eq!(
        wake.timestamp(),
        pending[0].retry_at,
        "a queued pull must not wake the worker continuously"
    );
    let changes = || fixture.observer.workspaces.lock().unwrap().clone();
    assert_eq!(changes(), [WorkspaceChangeSource::UserIntent; 3]);

    // Another device's copy is merged in on the retry, so applying the result
    // is a store write with its own source.
    let other = Fixture::new("retry-other");
    other.add_event("from another device");
    *fixture.transport.remote.lock().unwrap() = Some(other.backup.snapshot().unwrap());
    let retried = fixture.sync(Direction::Upload).await;
    assert_eq!(fixture.pushes(), 2);
    let receipt = retried.tasks.iter().find(|row| row.id == task).unwrap();
    assert_eq!(receipt.deliveries[0].status, DeliveryStatus::Completed);
    assert_eq!(retried.providers[0].failure, None);
    assert_eq!(changes().last(), Some(&WorkspaceChangeSource::CloudSync));
}

#[tokio::test]
async fn history_and_observer_failures_do_not_retry_a_completed_delivery() {
    let fixture = Fixture::new("broken-observer");
    fixture.add_event("saved");
    fixture.observer.broken.store(true, Ordering::SeqCst);
    fixture
        .transport
        .fail_versions
        .store(true, Ordering::SeqCst);

    let state = fixture.sync(Direction::Upload).await;
    assert_eq!(fixture.pushes(), 1);
    assert_eq!(
        state.tasks[0].deliveries[0].status,
        DeliveryStatus::Completed
    );
    assert_eq!(state.providers[0].failure, None);
    assert!(state.providers[0].last_synced_at.is_some());
    fixture.resume().await;
    assert_eq!(fixture.pushes(), 1);
}

#[tokio::test]
async fn provider_panic_is_settled_and_the_same_delivery_can_retry() {
    let fixture = Fixture::new("provider-panic");
    fixture.add_event("saved");
    fixture.transport.panic_push.store(true, Ordering::SeqCst);

    let error = fixture
        .sync
        .sync(fixture.services(), Direction::Upload)
        .await
        .unwrap_err();
    assert_eq!(error, CloudSyncError::Task(RuntimeTaskError::Panicked));
    assert_eq!(
        error.to_string(),
        "Cloud sync worker failed; the saved task will retry."
    );
    let pending = fixture.sync.state().unwrap();
    assert!(!pending.syncing);
    assert_eq!(
        pending.tasks[0].deliveries[0].status,
        DeliveryStatus::Pending
    );
    assert_eq!(pending.tasks[0].deliveries[0].retry_at, 0);
    let task = pending.tasks[0].id.clone();

    let retried = fixture.sync(Direction::Upload).await;
    let receipt = retried.tasks.iter().find(|row| row.id == task).unwrap();
    assert_eq!(receipt.deliveries[0].status, DeliveryStatus::Completed);
}

#[tokio::test]
async fn caller_drop_does_not_cancel_delivery_or_overwrite_a_new_local_edit() {
    let fixture = Fixture::new("caller-drop");
    fixture.add_event("before");
    fixture.transport.block_push.store(true, Ordering::SeqCst);
    let sync = fixture.sync.clone();
    let services = fixture.services();
    let caller = tokio::spawn(async move { sync.sync(services, Direction::Upload).await });
    fixture.transport.started.notified().await;

    fixture.add_event("during-network");
    caller.abort();
    fixture.transport.release.notify_one();

    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if fixture.sync.state().unwrap().tasks.iter().any(|task| {
                task.deliveries
                    .iter()
                    .all(|delivery| delivery.status == DeliveryStatus::Completed)
            }) {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(fixture.store.user_rows("personal_events").unwrap().len(), 2);
}

#[tokio::test]
async fn shutdown_interrupts_remote_work_and_leaves_delivery_retryable() {
    let fixture = Fixture::new("shutdown");
    fixture.add_event("pending");
    fixture.transport.block_push.store(true, Ordering::SeqCst);
    let sync = fixture.sync.clone();
    let services = fixture.services();
    let caller = tokio::spawn(async move { sync.sync(services, Direction::Upload).await });
    fixture.transport.started.notified().await;

    tokio::time::timeout(Duration::from_secs(2), fixture.sync.shutdown())
        .await
        .unwrap();
    assert!(matches!(
        caller.await.unwrap(),
        Err(CloudSyncError::Stopped)
    ));
    let state = fixture.sync.state().unwrap();
    assert!(!state.syncing);
    assert_eq!(state.tasks[0].deliveries[0].status, DeliveryStatus::Pending);
    assert_eq!(state.tasks[0].deliveries[0].retry_at, 0);
}

#[tokio::test]
async fn pending_apply_survives_journal_failure_and_replays() {
    let fixture = Fixture::new("pending-apply-commit-failure");
    let source = Fixture::new("pending-apply-commit-source");
    source.add_event("replayed");
    let document = source.backup.snapshot().unwrap();
    fixture.journal(|journal| journal.pending_apply = Some(document));

    let connection = rusqlite::Connection::open(&fixture.sync.0.journal.path).unwrap();
    connection
        .execute_batch(
            "CREATE TRIGGER fail_pending_apply_ack BEFORE UPDATE ON journal
             BEGIN SELECT RAISE(FAIL, 'injected journal failure'); END;",
        )
        .unwrap();
    drop(connection);

    assert!(matches!(
        fixture.sync.resume(fixture.services()).await,
        Err(CloudSyncError::Storage(_))
    ));
    assert!(fixture
        .sync
        .0
        .journal
        .read(|journal| journal.pending_apply.is_some())
        .unwrap());
    // The record tables are applied in the same attempt, before the journal
    // acknowledgement fails.
    assert_eq!(fixture.store.user_rows("personal_events").unwrap().len(), 1);

    let connection = rusqlite::Connection::open(&fixture.sync.0.journal.path).unwrap();
    connection
        .execute_batch("DROP TRIGGER fail_pending_apply_ack")
        .unwrap();
    drop(connection);

    fixture.resume().await;
    // The replay applies the records again without duplicating them.
    assert_eq!(fixture.store.user_rows("personal_events").unwrap().len(), 1);
    assert!(fixture
        .sync
        .0
        .journal
        .read(|journal| journal.pending_apply.is_none())
        .unwrap());
}

/// Overwrites in one window share the pre-edit recovery point. Restoring
/// during the same window still leaves a way back to the latest edit.
#[tokio::test]
async fn nearby_uploads_share_one_history_entry_across_restart_and_restore_can_be_undone() {
    let provider = CloudProvider::GoogleDrive;
    let clouds = Arc::new(MemoryClouds::default());
    let mut device = Fixture::on("nearby-uploads", &[provider], &clouds);
    device.automatic();
    for title in ["base", "first", "second"] {
        device.add_event(title);
        device.changed().await;
        device.resume().await;
    }
    device.restart().await;
    device.add_event("third");
    let state = device.sync(Direction::Upload).await;
    assert_eq!(
        clouds.titles(provider),
        ["base", "first", "second", "third"]
    );
    assert_eq!(state.history.len(), 1);
    assert_eq!(clouds.0.lock().unwrap()[&provider].previous.len(), 1);
    let restored = device
        .sync
        .restore(device.services(), state.history[0].id.clone())
        .await
        .unwrap();
    assert_eq!(device.titles(), ["base"]);
    assert_eq!(restored.history.len(), 2);
    device
        .sync
        .restore(device.services(), restored.history[0].id.clone())
        .await
        .unwrap();
    assert_eq!(device.titles(), ["base", "first", "second", "third"]);
}

/// A pull upgrades a readable envelope once, preserving remote-only data
/// and giving Restore the exact prior document on either provider.
#[tokio::test]
async fn readable_cloud_copies_upgrade_once_and_remain_restorable() {
    for (provider, legacy_schema) in [(CloudProvider::GoogleDrive, 7), (CloudProvider::Icloud, 8)] {
        let clouds = Arc::new(MemoryClouds::default());
        let source = Fixture::on("migration-source", &[provider], &clouds);
        source.add_event("remote only");
        source.sync(Direction::Upload).await;
        let old = {
            let mut storage = clouds.0.lock().unwrap();
            let file = storage.get_mut(&provider).unwrap();
            file.format_version = 2;
            file.document["schemaVersion"] = json!(legacy_schema);
            file.document["tables"]["settings"]
                .as_array_mut()
                .unwrap()
                .push(json!({
                    "key": "userPreferences", "value": {"theme": "moss", "notifications": {"classes": false}},
                    "updatedAt": "2026-10-21T00:00:00Z", "updatedBy": "old-device", "rev": 30, "source": "user"
                }));
            file.clone()
        };

        let device = Fixture::on("migration-target", &[provider], &clouds);
        device.add_event("local only");
        let state = device.sync(Direction::Pull).await;
        assert_eq!(device.titles(), ["local only", "remote only"]);
        assert_eq!(clouds.titles(provider), ["local only", "remote only"]);
        let upgraded = clouds.0.lock().unwrap()[&provider].clone();
        assert_eq!(upgraded.format_version, 3);
        assert_eq!(upgraded.revision, old.revision + 1);
        assert_eq!(upgraded.previous[0].document, old.document);
        let theme = |file: &document::CloudWorkspaceFile| {
            file.document["tables"]["settings"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["key"] == "preference.theme")
                .map(|row| row["value"].clone())
        };
        assert_eq!(theme(&upgraded), Some(json!("moss")));
        let settings = || device.store.load_workspace().unwrap()["settings"].clone();
        assert_eq!(settings()["theme"], "moss");
        assert_eq!(settings()["notifications"]["exams"], false);
        let old_version = state
            .versions
            .iter()
            .find(|version| version.provider == provider)
            .expect("the previous copy has a restorable version");

        device.sync(Direction::Pull).await;
        assert_eq!(
            clouds.0.lock().unwrap()[&provider].revision,
            upgraded.revision
        );

        device
            .store
            .put_workspace_setting("preference.theme", json!("warm"))
            .unwrap();
        device.sync(Direction::Upload).await;
        assert_eq!(
            theme(&clouds.0.lock().unwrap()[&provider]),
            Some(json!("warm"))
        );
        device
            .sync
            .restore(device.services(), old_version.id.clone())
            .await
            .unwrap();
        assert_eq!(device.titles(), ["remote only"]);
        assert_eq!(clouds.titles(provider), ["remote only"]);
        assert_eq!(settings()["theme"], "moss");
        assert_eq!(
            theme(&clouds.0.lock().unwrap()[&provider]),
            Some(json!("moss"))
        );
    }
}

/// For backup formats before the readable range, this
/// device's data counts as current. Its copy is replaced at once, unmerged
/// and without history, and an apply queued in it is dropped. A newer
/// build's copy is never overwritten: the provider waits for an update.
#[tokio::test]
async fn an_older_format_is_replaced_at_once_and_a_newer_one_waits_for_an_update() {
    use CloudProvider::GoogleDrive as Drive;
    let clouds = Arc::new(MemoryClouds::default());
    let old = Fixture::on("format-old", &[Drive], &clouds);
    old.add_event("from the old build");
    old.sync(Direction::Upload).await;
    let at_format = |format: u64| {
        let mut clouds = clouds.0.lock().unwrap();
        let file = clouds.get_mut(&Drive).unwrap();
        file.document["schemaVersion"] = json!(format);
        file.document.clone()
    };
    let queued = at_format(5);

    let device = Fixture::on("format-new", &[Drive], &clouds);
    device.add_event("on this device");
    device.journal(|journal| journal.pending_apply = Some(queued));
    // Even a pull replaces it.
    let state = device.sync(Direction::Pull).await;
    assert!(device
        .sync
        .0
        .journal
        .read(|journal| journal.pending_apply.is_none())
        .unwrap());
    assert_eq!(device.titles(), ["on this device"]);
    assert_eq!(
        clouds.document(Drive)["schemaVersion"],
        BACKUP_SCHEMA_VERSION
    );
    assert_eq!(clouds.titles(Drive), ["on this device"]);
    assert!(clouds.0.lock().unwrap()[&Drive].previous.is_empty());
    assert_eq!(state.providers[0].failure, None);
    assert_eq!(state.providers[0].blocked, None);

    at_format(BACKUP_SCHEMA_VERSION + 1);
    device.add_event("edited here");
    let state = device.sync(Direction::Upload).await;
    assert_eq!(
        state.providers[0].blocked,
        Some(FormatMismatch {
            found: BACKUP_SCHEMA_VERSION + 1,
            supported: BACKUP_SCHEMA_VERSION
        })
    );
    // Answered, not cooling down: nothing is due until an update, and the
    // copy is left as it was.
    assert!(state
        .tasks
        .iter()
        .flat_map(|task| &task.deliveries)
        .all(|delivery| delivery.status == DeliveryStatus::Completed));
    device.automatic();
    device.add_event("later");
    device.changed().await;
    let journal = device
        .sync
        .0
        .journal
        .read(|journal| journal.clone())
        .unwrap();
    assert_eq!(queue_due(&journal, app_infra::clock::now()), None);
    assert_eq!(
        clouds.document(Drive)["schemaVersion"],
        BACKUP_SCHEMA_VERSION + 1
    );
}

#[tokio::test]
async fn idle_pass_neither_rewrites_the_journal_nor_publishes() {
    let fixture = Fixture::new("idle-pass");
    let path = fixture.sync.0.journal.path.clone();
    let sentinel = || {
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute("UPDATE journal SET value='sentinel' WHERE id=1", [])
            .unwrap();
    };
    let stored = || -> String {
        rusqlite::Connection::open(&path)
            .unwrap()
            .query_row("SELECT value FROM journal WHERE id=1", [], |row| row.get(0))
            .unwrap()
    };
    sentinel();
    fixture.resume().await;
    fixture.resume().await;
    assert_eq!(stored(), "sentinel");
    assert!(fixture.observer.states.lock().unwrap().is_empty());

    fixture.automatic();
    assert_ne!(stored(), "sentinel");
}

/// iCloud on the iPhone and Drive on the Android phone were started apart, so
/// their copies carry different workspace ids, and Android's backup import
/// put it a restore generation ahead. A Mac with both providers must join them
/// instead of rejecting either; every device then ends on one workspace with
/// every record, including a never-synced tablet that brings its own data.
#[tokio::test]
async fn copies_started_separately_merge_across_providers_and_every_device_converges() {
    use CloudProvider::{GoogleDrive as Drive, Icloud};
    let clouds = Arc::new(MemoryClouds::default());
    let android = Fixture::on("join-android", &[Drive], &clouds);
    android.add_event("android");
    // A restore uploads at once, as an ordinary newest edit.
    let imported = android.backup.snapshot().unwrap();
    android
        .sync
        .restore_document(android.services(), imported)
        .await
        .unwrap();
    assert_eq!(clouds.titles(Drive), ["android"]);
    let iphone = Fixture::on("join-iphone", &[Icloud], &clouds);
    iphone.add_event("iphone");
    iphone.sync(Direction::Upload).await;

    let mac = Fixture::on("join-mac", &[Drive, Icloud], &clouds);
    mac.add_event("mac");
    let state = mac.sync(Direction::Upload).await;
    assert!(state.providers.iter().all(|row| row.failure.is_none()));
    let all = ["android", "iphone", "mac"].map(String::from).to_vec();
    assert_eq!(mac.titles(), all);
    for provider in [Drive, Icloud] {
        assert_eq!(clouds.titles(provider), all, "{provider:?}");
    }

    let tablet = Fixture::on("join-tablet", &[Drive], &clouds);
    tablet.add_event("tablet");
    for device in [&iphone, &android, &tablet] {
        device.sync(Direction::Pull).await;
    }
    assert_eq!(iphone.titles(), all);
    assert_eq!(android.titles(), all);
    assert_eq!(
        tablet.titles(),
        ["android", "iphone", "mac", "tablet"].map(String::from),
        "a device that never met the cloud keeps its records"
    );
    for device in [android, iphone, mac, tablet] {
        device.sync.shutdown().await;
    }
}

/// A cloud the person turns on syncs from then on. One that is on already,
/// as iCloud is from the start, leaves the automatic switch as it was.
#[tokio::test]
async fn turning_a_cloud_on_starts_automatic_sync() {
    use CloudProvider::{GoogleDrive as Drive, Icloud};
    struct SignedIn;
    impl CloudSignIn for SignedIn {
        fn signed_in(&self) -> Result<bool, CloudSyncError> {
            Ok(true)
        }
        fn sign_in(&self) -> CloudFuture<'_, ()> {
            Box::pin(async { Ok(()) })
        }
    }
    let clouds = Arc::new(MemoryClouds::default());
    let windows = Fixture::on("turn-on-windows", &[Drive], &clouds);
    windows.add_event("windows");
    windows.sync(Direction::Upload).await;

    let mac = Fixture::on("turn-on-mac", &[Drive, Icloud], &clouds);
    mac.add_event("mac");
    let set = |provider, on| {
        mac.sync
            .set_enabled(mac.services(), provider, on, &SignedIn)
    };
    assert!(!set(Drive, false).await.unwrap().automatic);
    assert!(!set(Icloud, true).await.unwrap().automatic);
    assert!(set(Drive, true).await.unwrap().automatic);
    mac.resume().await;
    assert_eq!(clouds.titles(Drive), ["mac", "windows"]);
    mac.resume().await;
    assert_eq!(mac.titles(), ["mac", "windows"]);

    mac.sync.set_automatic(mac.services(), false).await.unwrap();
    assert!(!set(Drive, true).await.unwrap().automatic);
    for device in [windows, mac] {
        device.sync.shutdown().await;
    }
}

/// A Mac with both providers stays open while the iPhone writes to iCloud.
/// Without a local edit on the Mac, its hourly remote check must still bring
/// the change to the Drive-only Android phone.
#[tokio::test]
async fn a_device_with_both_providers_relays_on_its_remote_checks_without_a_local_edit() {
    use CloudProvider::{GoogleDrive as Drive, Icloud};
    let clouds = Arc::new(MemoryClouds::default());
    let mac = Fixture::on("relay-mac", &[Drive, Icloud], &clouds);
    mac.automatic();
    mac.add_event("mac");
    mac.sync(Direction::Upload).await;
    let iphone = Fixture::on("relay-iphone", &[Icloud], &clouds);
    iphone.sync(Direction::Pull).await;
    iphone.add_event("iphone");
    iphone.sync(Direction::Upload).await;
    assert_eq!(clouds.titles(Drive), ["mac"]);

    // Coming to the front within five minutes of the last check reads nothing.
    mac.resume().await;
    assert_eq!(mac.titles(), ["mac"]);

    // A scheduled check sees iCloud's new version.
    mac.age_remote_check(2);
    // The pass a periodic `tick` runs, without the shell's front signal.
    mac.sync.resume_inner(&mac.services()).await.unwrap();
    assert_eq!(mac.titles(), ["iphone", "mac"]);
    assert_eq!(clouds.titles(Drive), ["mac"]);
    assert!(mac.sync.state().unwrap().tasks.iter().any(|task| {
        task.direction == Direction::Upload
            && task.deliveries.iter().any(|delivery| {
                delivery.provider == Drive && delivery.status == DeliveryStatus::Pending
            })
    }));

    // The next pass sends it without advancing the clock.
    mac.resume().await;
    assert_eq!(clouds.titles(Drive), ["iphone", "mac"]);
    let android = Fixture::on("relay-android", &[Drive], &clouds);
    android.sync(Direction::Pull).await;
    assert_eq!(android.titles(), ["iphone", "mac"]);
    for device in [android, iphone, mac] {
        device.sync.shutdown().await;
    }
}
