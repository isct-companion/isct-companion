use super::document::{DocumentCloud, DocumentError, DocumentFuture, ObjectStore, StoredObject};
use super::history::history;
use super::queue::queue_due;
use super::*;
use app_infra::tasks::RuntimeTaskError;
use app_local::{store::WorkspaceChangeSource, test_support::backup::Fixture as Backup};
use app_rules::merge::document::records_at;
use app_rules::workspace::backup::BACKUP_SCHEMA_VERSION;
use automerge::{transaction::Transactable, ROOT};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tokio::sync::Notify;
use Ordering::SeqCst;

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
    journal.observe("1", true);
    assert!(journal.jobs.is_empty());
    journal.state.automatic = true;
    journal.observe("2", true);
    journal.observe("3", true);
    journal.observe("3", true);
    assert_eq!(journal.jobs.len(), 2);
    journal.observe("4", false);
    assert_eq!(journal.jobs.len(), 2);
    assert_eq!(journal.state.local_version, "4");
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
    let (mac, pixel, ipad) = ("Mac", "Pixel 8", "Study iPad");
    let versions = [
        ("drive:3", drive, "2026-10-29T08:00:00Z", pixel),
        ("icloud:7", icloud, "2026-10-30T11:00:00Z", mac),
        ("drive:4", drive, "2026-10-30T11:00:00Z", mac),
        ("icloud:6", icloud, "2026-10-29T20:00:00Z", ipad),
        ("icloud:5", icloud, "2026-10-29T07:00:00Z", ipad),
        // Older than four weeks.
        ("icloud:1", icloud, "2026-09-01T00:00:00Z", ipad),
    ]
    .map(|(id, provider, saved_at, device)| CloudVersion {
        id: id.into(),
        provider,
        saved_at: saved_at.into(),
        device: device.into(),
    });
    let rows = history(&versions)
        .into_iter()
        .map(|entry| (entry.id, entry.device, entry.providers))
        .collect::<Vec<_>>();
    assert_eq!(
        rows,
        [
            ("icloud:7".into(), mac.into(), vec![icloud, drive]),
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
    journal.enqueue("1", Direction::Upload);
    journal.enqueue("2", Direction::Upload);
    journal.enqueue("2", Direction::Upload);
    assert_eq!(journal.jobs.len(), 2);
    let id = journal.jobs[0].task.id.clone();
    journal.jobs[0].task.deliveries[0].status = DeliveryStatus::Running;
    let mut restored: Journal =
        serde_json::from_str(&serde_json::to_string(&journal).unwrap()).unwrap();
    restored.recover();
    assert_eq!(restored.jobs[0].task.id, id);
    assert_eq!(restored.jobs[0].task.deliveries[0].status, DeliveryStatus::Pending);
    assert_eq!(restored.jobs[0].task.version, "1");
}

#[test]
fn pull_deliveries_remain_explicit_and_provider_acknowledgements_independent() {
    let mut journal = journal();
    let mut second = journal.state.providers[0].clone();
    second.provider = CloudProvider::Icloud;
    journal.state.providers.push(second);
    journal.state.providers[0].synced_version = Some("1".into());
    journal.enqueue("1", Direction::Upload);
    assert_eq!(journal.jobs[0].task.deliveries.len(), 1);
    assert_eq!(journal.jobs[0].task.deliveries[0].provider, CloudProvider::Icloud);
    journal.enqueue("1", Direction::Pull);
    assert_eq!(journal.jobs[1].task.deliveries.len(), 2);
    assert!(!journal.state.automatic);
    journal.jobs[0].task.deliveries[0].status = DeliveryStatus::Completed;
    let receipt = journal.jobs[0].clone();
    journal.enqueue("2", Direction::Upload);
    journal.enqueue("3", Direction::Upload);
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
    assert_eq!(upload.task.version, "3");
}

#[test]
fn unsupported_provider_deliveries_do_not_replay_and_supported_provider_can_return() {
    let journal_file = temporary("provider-build").join("cloud.sqlite");
    std::fs::create_dir_all(journal_file.parent().unwrap()).unwrap();
    let providers = [CloudProvider::GoogleDrive, CloudProvider::Icloud];
    let store = JournalStore::open(journal_file.clone(), &providers, &providers).unwrap();
    store
        .change(|journal| {
            journal.enqueue("1", Direction::Upload);
            Ok(())
        })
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
            // What a version before the document listed is not offered.
            for id in [
                format!("icloud@{}", "a".repeat(64)),
                format!("icloud@{synced}"),
                "icloud:1".into(),
            ] {
                journal.state.versions.push(CloudVersion {
                    id,
                    provider: CloudProvider::Icloud,
                    saved_at: synced.clone(),
                    device: "mac".into(),
                });
            }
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
    assert_eq!(state.tasks[0].deliveries[0].provider, CloudProvider::GoogleDrive);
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
    remote: Mutex<Option<AutoCommit>>,
    fail_push: AtomicBool,
    pushes: AtomicUsize,
    reads: AtomicUsize,
    started: Notify,
    release: Notify,
    block_push: AtomicBool,
    panic_push: AtomicBool,
}

impl CloudTransport for FakeTransport {
    fn disconnect(&self, _provider: CloudProvider) -> Result<(), CloudSyncError> {
        Ok(())
    }

    fn read(&self, _provider: CloudProvider) -> CloudFuture<'_, Option<CloudCopy>> {
        Box::pin(async move {
            self.reads.fetch_add(1, SeqCst);
            let remote = self.remote.lock().unwrap().clone();
            Ok(remote.map(|document| CloudCopy { document, current: true }))
        })
    }

    fn push<'a>(
        &'a self,
        _provider: CloudProvider,
        mut document: AutoCommit,
        _device: &'a str,
    ) -> CloudFuture<'a, AutoCommit> {
        Box::pin(async move {
            self.pushes.fetch_add(1, SeqCst);
            self.started.notify_one();
            if self.block_push.load(SeqCst) {
                self.release.notified().await;
            }
            assert!(!self.panic_push.swap(false, SeqCst), "fake provider panic");
            if self.fail_push.swap(false, SeqCst) {
                return Err(CloudSyncError::Document(DocumentError::failed(
                    app_rules::error::ErrorCode::Network,
                    "offline",
                )));
            }
            let mut remote = self.remote.lock().unwrap();
            if let Some(kept) = remote.as_mut() {
                document.merge(kept).unwrap();
            }
            *remote = Some(document.clone());
            Ok(document)
        })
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
        if self.broken.load(SeqCst) {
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

const DOCUMENT: &str = "IsctCompanion.automerge";
const OLD_FILE: &str = "IsctCompanion.json";

/// Every provider's objects in memory, behind the real `DocumentCloud`, so
/// devices with different provider sets can share clouds the way real ones do.
/// An object's tag counts its writes.
#[derive(Default)]
struct MemoryClouds(Mutex<HashMap<(CloudProvider, String), StoredObject>>);

impl ObjectStore for Arc<MemoryClouds> {
    fn read<'a>(
        &'a self,
        provider: CloudProvider,
        name: &'a str,
    ) -> DocumentFuture<'a, Vec<StoredObject>> {
        Box::pin(async move { Ok(self.object(provider, name).into_iter().collect()) })
    }

    fn write<'a>(
        &'a self,
        provider: CloudProvider,
        name: &'a str,
        bytes: Vec<u8>,
        replaces: Vec<String>,
    ) -> DocumentFuture<'a, ()> {
        Box::pin(async move {
            let tag = self.object(provider, name).map(|held| held.tag);
            if tag.as_ref() != replaces.first() {
                return Err(DocumentError::Conflict);
            }
            let writes: u64 = tag.map_or(0, |tag| tag.parse().unwrap());
            self.put(provider, name, bytes, writes + 1);
            Ok(())
        })
    }

    fn disconnect(&self, _provider: CloudProvider) -> Result<(), DocumentError> {
        Ok(())
    }
}

impl MemoryClouds {
    fn object(&self, provider: CloudProvider, name: &str) -> Option<StoredObject> {
        self.0
            .lock()
            .unwrap()
            .get(&(provider, name.into()))
            .cloned()
    }

    fn put(&self, provider: CloudProvider, name: &str, bytes: Vec<u8>, writes: u64) {
        let object = StoredObject { bytes, tag: writes.to_string() };
        self.0
            .lock()
            .unwrap()
            .insert((provider, name.into()), object);
    }

    fn old_file(&self, provider: CloudProvider) -> Value {
        serde_json::from_slice(&self.object(provider, OLD_FILE).unwrap().bytes).unwrap()
    }

    fn document(&self, provider: CloudProvider) -> AutoCommit {
        AutoCommit::load(&self.object(provider, DOCUMENT).unwrap().bytes).unwrap()
    }

    fn titles(&self, provider: CloudProvider) -> Vec<String> {
        document_titles(&mut self.document(provider))
    }
}

/// A file as versions with backup formats up to 10 keep, around the records
/// of `device`.
fn old_file(device: &Fixture, schema: u64) -> Value {
    let mut document = device.local.backup.snapshot().unwrap();
    document["schemaVersion"] = json!(schema);
    json!({"format":"IsctCompanion","formatVersion":2,"revision":7,"version":"v",
        "updatedAt":"2026-10-21T00:00:00Z","updatedBy":"old-device","document":document,
        "previous":[]})
}

fn document_titles(document: &mut AutoCommit) -> Vec<String> {
    let events = records_at(document, "personal_events", app_infra::clock::now()).unwrap();
    let rows: Vec<Value> = events
        .values()
        .map(|record| Value::Object(record.row("personal_events")))
        .collect();
    titles(&rows)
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
    local: Backup,
    sync: CloudSync,
    transport: Arc<FakeTransport>,
    /// Replaces `transport` for devices on shared `MemoryClouds`.
    clouds: Option<Arc<dyn CloudTransport>>,
    observer: Arc<FakeObserver>,
}

impl Fixture {
    fn new() -> Self {
        Self::with(&[CloudProvider::GoogleDrive], None)
    }

    /// A device with these providers on, sharing `clouds` with other devices.
    fn on(providers: &[CloudProvider], clouds: &Arc<MemoryClouds>) -> Self {
        let transport = DocumentCloud::new(clouds.clone(), None);
        Self::with(providers, Some(Arc::new(transport)))
    }

    fn with(providers: &[CloudProvider], clouds: Option<Arc<dyn CloudTransport>>) -> Self {
        let local = Backup::default();
        let observer = Arc::new(FakeObserver::default());
        local.store.observe(observer.clone());
        let sync = CloudSync::new(local.root.join("cloud.sqlite"), providers, providers).unwrap();
        Self {
            local,
            sync,
            transport: Arc::new(FakeTransport::default()),
            clouds,
            observer,
        }
    }

    fn services(&self) -> CloudServices {
        CloudServices {
            backup: self.local.backup.clone(),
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

    fn pushes(&self) -> usize {
        self.transport.pushes.load(SeqCst)
    }

    fn reads(&self) -> usize {
        self.transport.reads.load(SeqCst)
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
        self.sync =
            CloudSync::new(self.local.root.join("cloud.sqlite"), &providers, &providers).unwrap();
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

fn temporary(name: &str) -> PathBuf {
    app_local::test_support::folder(&format!("isct-cloud-sync-{name}"))
}

#[tokio::test]
async fn a_new_edit_restarts_the_quiet_period_without_delaying_queued_work() {
    let fixture = Fixture::new();
    let sync = &fixture.sync;
    sync.attach(fixture.services());
    sync.run_due().await.unwrap();
    sync.set_automatic(fixture.services(), true).await.unwrap();
    fixture.resume().await;
    assert_eq!(fixture.pushes(), 1);

    // One second left on the first save. The second gets a full quiet period.
    fixture.local.add_event("first");
    let now = app_infra::clock::now();
    *sync.0.capture_at.lock().unwrap() = Some(now + chrono::Duration::seconds(1));
    fixture.local.add_event("second");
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
    let mut remote = fixture.transport.remote.lock().unwrap().clone().unwrap();
    assert_eq!(document_titles(&mut remote), ["first", "second"]);

    fixture.local.add_event("queued");
    fixture.changed().await;
    // Consume the previous upload's notification before waiting for the next.
    fixture.transport.started.notified().await;
    fixture.transport.block_push.store(true, SeqCst);
    let worker = sync.clone();
    let pass = tokio::spawn(async move { worker.run_due().await });
    fixture.transport.started.notified().await;
    fixture.local.add_event("during upload");
    sync.request_capture();
    let deadline = *sync.0.capture_at.lock().unwrap();
    fixture.transport.block_push.store(false, SeqCst);
    fixture.transport.release.notify_one();
    pass.await.unwrap().unwrap();
    assert_eq!(sync.next_due(), deadline, "delivery must respect the quiet period");
    *sync.0.capture_at.lock().unwrap() = Some(app_infra::clock::now());
    sync.run_due().await.unwrap();
    sync.run_due().await.unwrap();
    assert_eq!(fixture.pushes(), 4);
    assert!(sync.state().unwrap().uploaded);
    sync.shutdown().await;
}

#[tokio::test]
async fn automatic_saves_upload_without_waiting_and_coalesce_pending_changes_across_restart() {
    let mut fixture = Fixture::new();
    fixture
        .sync
        .set_automatic(fixture.services(), true)
        .await
        .unwrap();
    fixture.resume().await;
    assert_eq!(fixture.pushes(), 1);
    for (number, title) in ["first", "second"].into_iter().enumerate() {
        fixture.local.add_event(title);
        fixture.changed().await;
        fixture.resume().await;
        assert_eq!(fixture.pushes(), number + 2);
    }
    for title in ["third", "fourth"] {
        fixture.local.add_event(title);
        fixture.changed().await;
    }
    fixture.restart().await;
    fixture.resume().await;
    assert_eq!(fixture.pushes(), 4, "a pending burst is one upload after restart");
    let uploaded = || document_titles(fixture.transport.remote.lock().unwrap().as_mut().unwrap());
    assert_eq!(uploaded().len(), 4);
    let reads = fixture.reads();
    fixture.local.add_event("fifth");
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
    assert_eq!(fixture.reads(), reads, "disabled providers cannot trigger reconciliation reads");
    fixture
        .sync
        .provider_result(fixture.services(), CloudProvider::GoogleDrive, true, None)
        .await
        .unwrap();
    fixture.resume().await;
    assert_eq!(fixture.pushes(), 5);
    assert_eq!(uploaded().len(), 5);
    fixture.changed().await;
    let idle_reads = fixture.reads();
    fixture.resume().await;
    assert_eq!(fixture.reads(), idle_reads);
    assert_eq!(fixture.pushes(), 5, "unchanged content stays local");
    fixture.local.add_event("manual");
    fixture.changed().await;
    fixture.sync(Direction::Upload).await;
    assert_eq!(fixture.pushes(), 6);
    fixture.sync.shutdown().await;
}

/// A device that only reads (a phone opened to check the timetable) never
/// uploads, so without a launch pull it would never see the Mac's edits.
#[tokio::test]
async fn automatic_launch_pulls_other_devices_changes_once_and_manual_launch_does_not() {
    let mac = Fixture::new();
    let mut phone = Fixture::new();
    phone.transport = mac.transport.clone();
    phone.automatic();
    // No cloud copy yet: quiet.
    let state = phone.resume().await;
    assert!(state.providers[0].failure.is_none());

    mac.local.add_event("from mac");
    mac.sync(Direction::Upload).await;
    phone.resume().await;
    assert!(
        phone
            .local
            .store
            .user_rows("personal_events")
            .unwrap()
            .is_empty(),
        "only the first pass of a launch pulls"
    );

    phone.restart().await;
    let pushes = mac.pushes();
    phone.resume().await;
    assert_eq!(
        phone
            .local
            .store
            .user_rows("personal_events")
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        mac.pushes(),
        pushes,
        "a pull that leaves this device level with the cloud uploads nothing"
    );

    let mut manual = Fixture::new();
    manual.transport = mac.transport.clone();
    manual.resume().await;
    assert!(manual
        .local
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
    let fixture = Fixture::new();
    fixture.local.add_event("first");
    fixture.transport.fail_push.store(true, SeqCst);

    let failed = fixture.sync(Direction::Upload).await;
    assert_eq!(fixture.pushes(), 1);
    assert_eq!(failed.tasks.len(), 1);
    assert_eq!(failed.tasks[0].deliveries[0].status, DeliveryStatus::Pending);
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
        fixture.local.add_event(name);
        fixture.changed().await;
    }
    let reads = fixture.reads();
    let waiting = fixture.resume().await;
    assert_eq!(fixture.reads(), reads);
    assert_eq!(fixture.pushes(), 1, "new saves must not bypass the provider cooldown");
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
    let other = Fixture::new();
    other.local.add_event("from another device");
    *fixture.transport.remote.lock().unwrap() = Some(other.local.backup.document().unwrap());
    let retried = fixture.sync(Direction::Upload).await;
    assert_eq!(fixture.pushes(), 2);
    let receipt = retried.tasks.iter().find(|row| row.id == task).unwrap();
    assert_eq!(receipt.deliveries[0].status, DeliveryStatus::Completed);
    assert_eq!(retried.providers[0].failure, None);
    assert_eq!(changes().last(), Some(&WorkspaceChangeSource::CloudSync));
}

#[tokio::test]
async fn an_observer_failure_does_not_retry_a_completed_delivery() {
    let fixture = Fixture::new();
    fixture.local.add_event("saved");
    fixture.observer.broken.store(true, SeqCst);

    let state = fixture.sync(Direction::Upload).await;
    assert_eq!(fixture.pushes(), 1);
    assert_eq!(state.tasks[0].deliveries[0].status, DeliveryStatus::Completed);
    assert_eq!(state.providers[0].failure, None);
    assert!(state.providers[0].last_synced_at.is_some());
    fixture.resume().await;
    assert_eq!(fixture.pushes(), 1);
}

#[tokio::test]
async fn provider_panic_is_settled_and_the_same_delivery_can_retry() {
    let fixture = Fixture::new();
    fixture.local.add_event("saved");
    fixture.transport.panic_push.store(true, SeqCst);

    let error = fixture
        .sync
        .sync(fixture.services(), Direction::Upload)
        .await
        .unwrap_err();
    assert_eq!(error, CloudSyncError::Task(RuntimeTaskError::Panicked));
    assert_eq!(error.to_string(), "Cloud sync worker failed; the saved task will retry.");
    let pending = fixture.sync.state().unwrap();
    assert!(!pending.syncing);
    assert_eq!(pending.tasks[0].deliveries[0].status, DeliveryStatus::Pending);
    assert_eq!(pending.tasks[0].deliveries[0].retry_at, 0);
    let task = pending.tasks[0].id.clone();

    let retried = fixture.sync(Direction::Upload).await;
    let receipt = retried.tasks.iter().find(|row| row.id == task).unwrap();
    assert_eq!(receipt.deliveries[0].status, DeliveryStatus::Completed);
}

#[tokio::test]
async fn caller_drop_does_not_cancel_delivery_or_overwrite_a_new_local_edit() {
    let fixture = Fixture::new();
    fixture.local.add_event("before");
    fixture.transport.block_push.store(true, SeqCst);
    let sync = fixture.sync.clone();
    let services = fixture.services();
    let caller = tokio::spawn(async move { sync.sync(services, Direction::Upload).await });
    fixture.transport.started.notified().await;

    fixture.local.add_event("during-network");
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
    assert_eq!(
        fixture
            .local
            .store
            .user_rows("personal_events")
            .unwrap()
            .len(),
        2
    );
}

#[tokio::test]
async fn shutdown_interrupts_remote_work_and_leaves_delivery_retryable() {
    let fixture = Fixture::new();
    fixture.local.add_event("pending");
    fixture.transport.block_push.store(true, SeqCst);
    let sync = fixture.sync.clone();
    let services = fixture.services();
    let caller = tokio::spawn(async move { sync.sync(services, Direction::Upload).await });
    fixture.transport.started.notified().await;

    tokio::time::timeout(Duration::from_secs(2), fixture.sync.shutdown())
        .await
        .unwrap();
    assert!(matches!(caller.await.unwrap(), Err(CloudSyncError::Stopped)));
    let state = fixture.sync.state().unwrap();
    assert!(!state.syncing);
    assert_eq!(state.tasks[0].deliveries[0].status, DeliveryStatus::Pending);
    assert_eq!(state.tasks[0].deliveries[0].retry_at, 0);
}

/// Uploads in one window share the recovery point before them. Restoring
/// during the same window still leaves a way back to the latest edit.
#[tokio::test]
async fn nearby_uploads_share_one_history_entry_across_restart_and_restore_can_be_undone() {
    let provider = CloudProvider::GoogleDrive;
    let clouds = Arc::new(MemoryClouds::default());
    let mut device = Fixture::on(&[provider], &clouds);
    device.automatic();
    device.local.add_event("base");
    device.changed().await;
    assert_eq!(device.resume().await.history, []);
    // Nothing of the test's length opens a window but a restore.
    let imported = device.local.backup.snapshot().unwrap();
    device.local.add_event("first");
    device
        .sync
        .restore_document(device.services(), imported)
        .await
        .unwrap();
    assert_eq!(device.local.events(), ["base"]);
    device.restart().await;
    let state = device.sync(Direction::Upload).await;
    assert_eq!(state.history.len(), 1);
    assert_eq!(state.history[0].device, document::device_kind());
    let undo = |state: &SyncState| {
        device
            .sync
            .restore(device.services(), state.history[0].id.clone())
    };
    let restored = undo(&state).await.unwrap();
    assert_eq!(device.local.events(), ["base", "first"]);
    assert_eq!(clouds.titles(provider), ["base", "first"]);
    assert_eq!(restored.history.len(), 2);
    undo(&restored).await.unwrap();
    assert_eq!(device.local.events(), ["base"]);
}

/// The first sync of this version, a pull included, takes in what the old
/// file holds, keeps the file and closes it to older versions.
#[tokio::test]
async fn an_old_cloud_file_is_converted_once_and_closed_to_older_versions() {
    for (provider, schema) in [(CloudProvider::GoogleDrive, 7), (CloudProvider::Icloud, 10)] {
        let clouds = Arc::new(MemoryClouds::default());
        let source = Fixture::new();
        source.local.add_event("remote only");
        let mut old = old_file(&source, schema);
        old["document"]["tables"]["settings"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "key": "userPreferences", "value": {"theme": "moss", "notifications": {"classes": false}},
                "updatedAt": "2026-10-21T00:00:00Z", "updatedBy": "old-device", "rev": 30, "source": "user"
            }));
        clouds.put(provider, OLD_FILE, serde_json::to_vec(&old).unwrap(), 1);

        let device = Fixture::on(&[provider], &clouds);
        device.local.add_event("local only");
        device.sync(Direction::Pull).await;
        assert_eq!(device.local.events(), ["local only", "remote only"]);
        assert_eq!(clouds.titles(provider), ["local only", "remote only"]);
        let settings = device.local.store.load_workspace().unwrap()["settings"].clone();
        assert_eq!(settings["theme"], "moss");
        assert_eq!(settings["notifications"]["exams"], false);

        let mut closed = clouds.old_file(provider);
        assert_eq!(closed["document"]["schemaVersion"], 11);
        closed["document"]["schemaVersion"] = json!(schema);
        let kept = closed["document"].as_object_mut().unwrap();
        assert_eq!(kept.remove("convertedFrom"), Some(json!(schema)));
        assert_eq!(closed, old, "its content stays");

        // Interrupted between the two writes, the next sync finishes.
        clouds
            .0
            .lock()
            .unwrap()
            .remove(&(provider, DOCUMENT.into()));
        let writes = clouds.object(provider, OLD_FILE).unwrap().tag;
        let next = Fixture::on(&[provider], &clouds);
        next.sync(Direction::Pull).await;
        assert_eq!(next.local.events(), ["remote only"]);
        assert_eq!(clouds.titles(provider), ["remote only"]);
        device.local.add_event("later");
        device.sync(Direction::Upload).await;
        assert_eq!(clouds.titles(provider), ["later", "local only", "remote only"]);
        assert_eq!(clouds.object(provider, OLD_FILE).unwrap().tag, writes);
    }
}

/// An old file of a format before the readable range gives nothing and is
/// closed like any. A newer version's copy is never overwritten: the provider
/// waits for an update.
#[tokio::test]
async fn an_unreadable_old_file_gives_nothing_and_a_newer_copy_waits_for_an_update() {
    use CloudProvider::GoogleDrive as Drive;
    let clouds = Arc::new(MemoryClouds::default());
    let source = Fixture::new();
    source.local.add_event("from the old build");
    let old = serde_json::to_vec(&old_file(&source, 5)).unwrap();
    clouds.put(Drive, OLD_FILE, old, 1);

    let device = Fixture::on(&[Drive], &clouds);
    device.local.add_event("on this device");
    let state = device.sync(Direction::Pull).await;
    assert_eq!(device.local.events(), ["on this device"]);
    assert_eq!(clouds.titles(Drive), ["on this device"]);
    assert_eq!(clouds.old_file(Drive)["document"]["convertedFrom"], 5);
    assert_eq!(state.providers[0].failure, None);
    assert_eq!(state.providers[0].blocked, None);

    let mut newer = clouds.document(Drive);
    newer
        .put(ROOT, "format", (BACKUP_SCHEMA_VERSION + 1).to_string())
        .unwrap();
    let newer = newer.save();
    clouds.put(Drive, DOCUMENT, newer.clone(), 9);
    device.local.add_event("edited here");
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
    device.local.add_event("later");
    device.changed().await;
    let journal = device
        .sync
        .0
        .journal
        .read(|journal| journal.clone())
        .unwrap();
    assert_eq!(queue_due(&journal, app_infra::clock::now()), None);
    assert_eq!(clouds.object(Drive, DOCUMENT).unwrap().bytes, newer);
}

#[tokio::test]
async fn idle_pass_neither_rewrites_the_journal_nor_publishes() {
    let fixture = Fixture::new();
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
/// their documents share no edit. A Mac with both providers must join them
/// instead of rejecting either; every device then ends on one workspace with
/// every record, including a never-synced tablet that brings its own data.
#[tokio::test]
async fn copies_started_separately_merge_across_providers_and_every_device_converges() {
    use CloudProvider::{GoogleDrive as Drive, Icloud};
    let clouds = Arc::new(MemoryClouds::default());
    let android = Fixture::on(&[Drive], &clouds);
    android.local.add_event("android");
    // A restore uploads at once, as an ordinary newest edit.
    let imported = android.local.backup.snapshot().unwrap();
    android
        .sync
        .restore_document(android.services(), imported)
        .await
        .unwrap();
    assert_eq!(clouds.titles(Drive), ["android"]);
    let iphone = Fixture::on(&[Icloud], &clouds);
    iphone.local.add_event("iphone");
    iphone.sync(Direction::Upload).await;

    let mac = Fixture::on(&[Drive, Icloud], &clouds);
    mac.local.add_event("mac");
    mac.sync(Direction::Upload).await;
    // Drive was written before iCloud's edits came in; they follow at once.
    let state = mac.resume().await;
    assert!(state.uploaded);
    let all = ["android", "iphone", "mac"].map(String::from).to_vec();
    assert_eq!(mac.local.events(), all);
    for provider in [Drive, Icloud] {
        assert_eq!(clouds.titles(provider), all, "{provider:?}");
    }

    let tablet = Fixture::on(&[Drive], &clouds);
    tablet.local.add_event("tablet");
    for device in [&iphone, &android, &tablet] {
        device.sync(Direction::Pull).await;
    }
    assert_eq!(iphone.local.events(), all);
    assert_eq!(android.local.events(), all);
    assert_eq!(
        tablet.local.events(),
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
    let windows = Fixture::on(&[Drive], &clouds);
    windows.local.add_event("windows");
    windows.sync(Direction::Upload).await;

    let mac = Fixture::on(&[Drive, Icloud], &clouds);
    mac.local.add_event("mac");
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
    assert_eq!(mac.local.events(), ["mac", "windows"]);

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
    let mac = Fixture::on(&[Drive, Icloud], &clouds);
    mac.automatic();
    mac.local.add_event("mac");
    mac.sync(Direction::Upload).await;
    let iphone = Fixture::on(&[Icloud], &clouds);
    iphone.sync(Direction::Pull).await;
    iphone.local.add_event("iphone");
    iphone.sync(Direction::Upload).await;
    assert_eq!(clouds.titles(Drive), ["mac"]);

    // Coming to the front within five minutes of the last check reads nothing.
    mac.resume().await;
    assert_eq!(mac.local.events(), ["mac"]);

    // A scheduled check sees iCloud's new version.
    mac.age_remote_check(2);
    // The pass a periodic `tick` runs, without the shell's front signal.
    mac.sync.resume_inner(&mac.services()).await.unwrap();
    assert_eq!(mac.local.events(), ["iphone", "mac"]);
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
    let android = Fixture::on(&[Drive], &clouds);
    android.sync(Direction::Pull).await;
    assert_eq!(android.local.events(), ["iphone", "mac"]);
    for device in [android, iphone, mac] {
        device.sync.shutdown().await;
    }
}

#[test]
fn a_clock_warning_clears_after_the_device_catches_up() {
    let mut journal = journal();
    let now = app_infra::clock::now().timestamp_millis();
    journal.latest_ms = now + 3_600_000;
    assert!(journal.public_state().clock_skew);
    journal.latest_ms = now;
    assert!(!journal.public_state().clock_skew);
}

#[test]
fn histories_keep_distinct_states_saved_at_the_same_time() {
    let versions = ['a', 'b'].map(|key| CloudVersion {
        id: format!("icloud@{}", key.to_string().repeat(64)),
        provider: CloudProvider::Icloud,
        saved_at: "2026-01-05T12:00:00Z".into(),
        device: "phone".into(),
    });
    assert_eq!(history(&versions).len(), 2);
}
