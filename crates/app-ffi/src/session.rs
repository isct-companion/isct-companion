//! The phones' session: opening Core with the shell's ports, the operations it
//! runs, and closing it.
use crate::{
    events::{Events, Subscription},
    json::{project, project_input},
    operation::{Operation, OperationResult},
    ports::*,
    types::*,
    JsonValue, SdkError,
};
use app_core::{
    cloud::{google_drive::GoogleDrive, CloudSync},
    ports::CloudServices,
    process::RuntimeTasks,
    school::SchoolAuthService,
    store::{BackupService, DataStore},
    Core,
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{atomic::AtomicU64, Arc, Mutex, MutexGuard, Weak},
};
use tokio::runtime::{Handle, Runtime};
use tokio_util::sync::CancellationToken;

#[derive(Clone, Debug, uniffi::Record)]
pub struct SessionConfig {
    pub data_directory: String,
    pub files_directory: String,
    pub app_version: String,
    /// Sent to Core's planner as the first `Hint::Network`.
    pub initial_network: SyncNetwork,
    /// A cold background launch waits for the OS opportunity before Core
    /// admits work. In particular a local opportunity cannot start reads.
    pub start_suspended: bool,
    pub cloud_providers: Vec<CloudProvider>,
    pub authorized_cloud_providers: Vec<CloudProvider>,
    /// The name the restore list shows for this device (the name the person
    /// gave it in the OS), if the OS gives one.
    pub device_name: Option<String>,
}
#[derive(Clone, Debug, uniffi::Record)]
pub struct Capabilities {
    pub school_browser: bool,
    pub cloud: bool,
    pub ocr: bool,
}
struct RuntimeOwner(Option<Runtime>);
impl Drop for RuntimeOwner {
    fn drop(&mut self) {
        if let Some(runtime) = self.0.take() {
            runtime.shutdown_background()
        }
    }
}
pub(crate) struct Inner {
    pub app_version: String,
    pub core: Arc<Core>,
    pub events: Arc<Events>,
    pub tasks: RuntimeTasks,
    pub handle: Handle,
    gate: Mutex<bool>,
    pub(crate) next_operation: AtomicU64,
    operations: Mutex<HashMap<u64, Weak<Operation>>>,
    shutdown: tokio::sync::Mutex<bool>,
    pub(crate) closed: CancellationToken,
    pub backup: BackupService,
    /// Always present so imports and restores go through the journal; the
    /// providers only run when the shell installed a `NativeCloud`.
    sync: CloudSync,
    sync_services: CloudServices,
    /// Drive's sign-in, when the shell installed a Drive port.
    drive: Option<DriveAuth>,
    /// Holds the school-login backup's password (`app_core::cloud::CredentialBackup`).
    pub(crate) credential_vault: crate::ports::Vault,
    capabilities: Capabilities,
    browser_shutdown_error: Option<Arc<Mutex<Option<SdkError>>>>,
    /// The Matrix driver every photo and camera scan goes through.
    #[cfg(feature = "ocr")]
    pub matrix: Arc<tool_matrix::MatrixCameraDriver>,
}
impl Inner {
    /// Fails once the session is closed.
    pub(crate) fn check_open(&self) -> Result<(), SdkError> {
        self.hold_open().map(drop)
    }
    /// [`Self::check_open`], and the session does not close while the answer
    /// is held.
    pub(crate) fn hold_open(&self) -> Result<MutexGuard<'_, bool>, SdkError> {
        let closed = self.gate.lock().map_err(|_| SdkError::closed())?;
        if *closed {
            return Err(SdkError::closed());
        }
        Ok(closed)
    }
    /// Keeps `operation` known, so that closing the session can cancel it.
    pub(crate) fn keep_operation(&self, operation: &Arc<Operation>) -> Result<(), SdkError> {
        let mut operations = self.operations.lock().map_err(|_| SdkError::closed())?;
        operations.retain(|_, held| held.strong_count() > 0);
        operations.insert(operation.id, Arc::downgrade(operation));
        Ok(())
    }

    /// The journal and its providers, when the shell installed a cloud store.
    pub(crate) fn cloud(&self) -> Result<(&CloudSync, &CloudServices), SdkError> {
        if self.capabilities.cloud {
            Ok((&self.sync, &self.sync_services))
        } else {
            Err(unavailable("Cloud transport"))
        }
    }
    /// Drive's app-data folder, where the encrypted school-login backup is.
    pub(crate) fn credential_files(&self) -> Result<GoogleDrive<DriveAuth>, SdkError> {
        let drive = self
            .drive
            .clone()
            .ok_or_else(|| unavailable("Google Drive"))?;
        Ok(GoogleDrive::new(drive)?)
    }
}
/// Answers to one list of queries, over one state of the records.
#[derive(Clone, Debug, uniffi::Record)]
pub struct ScheduleSnapshot {
    pub values: Vec<WorkspaceQueryResult>,
    /// The changes the values read; re-query when an event names one.
    pub reads: Vec<WorkspaceChange>,
    /// The commit sequence read before the values; drop the answer when a
    /// `WorkspaceChanged` event with a larger `seq` has been heard.
    pub seq: u64,
    /// A digest of each value's content, in order: a value whose digest
    /// equals the shown one's changed nothing, so it is not set again.
    pub hashes: Vec<String>,
    /// When the values change with time alone, with no commit to announce
    /// it (an open assignment's deadline, an exam's end): a held answer is
    /// read again from then.
    pub valid_until: Option<String>,
}

#[derive(uniffi::Object)]
pub struct Session {
    pub(crate) inner: Arc<Inner>,
    runtime: Mutex<RuntimeOwner>,
    #[cfg(any(target_os = "ios", target_os = "android"))]
    pub(crate) campus_job: Mutex<Option<(String, Arc<Operation>)>>,
}
impl Inner {
    fn native_close_result(&self) -> Result<(), SdkError> {
        if let Some(error) = &self.browser_shutdown_error {
            if let Some(error) = error.lock().map_err(|_| SdkError::closed())?.clone() {
                return Err(error);
            }
        }
        Ok(())
    }
    async fn close(&self) -> Result<(), SdkError> {
        let mut done = self.shutdown.lock().await;
        if *done {
            return self.native_close_result();
        }
        *self.gate.lock().map_err(|_| SdkError::closed())? = true;
        self.tasks.close();
        self.closed.cancel();
        #[cfg(not(feature = "demo"))]
        self.core.cancel_exam_share();
        if let Ok(operations) = self.operations.lock() {
            for op in operations.values().filter_map(Weak::upgrade) {
                if op.cancellable {
                    op.cancellation.cancel()
                }
            }
        }
        self.core.shutdown().await;
        self.tasks.wait().await;
        self.events.close();
        *done = true;
        self.native_close_result()
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        let Ok(owner) = self.runtime.get_mut() else {
            return;
        };
        let Some(runtime) = owner.0.take() else {
            return;
        };
        let inner = self.inner.clone();
        // A foreign finalizer must not block or drop a Tokio runtime on a UI thread.
        let owner = RuntimeOwner(Some(runtime));
        let _ = std::thread::Builder::new()
            .name("app-core-close".into())
            .spawn(move || {
                if let Some(runtime) = owner.0.as_ref() {
                    let _ = runtime.block_on(inner.close());
                }
            });
    }
}
impl Session {
    pub(crate) async fn shutdown_with_timeout(
        &self,
        limit: std::time::Duration,
    ) -> Result<(), SdkError> {
        let inner = self.inner.clone();
        let drain = self.inner.handle.spawn(async move { inner.close().await });
        // Expiry detaches only this wait. The runtime still owns the drain and
        // every admitted commit, and callers may wait for shutdown again.
        self.inner
            .handle
            .spawn(async move {
                tokio::time::timeout(limit, drain)
                    .await
                    .map_err(|_| {
                        SdkError::new(
                            ErrorCode::Timeout,
                            "Shutdown is still draining owned work; retry shutdown to wait again",
                        )
                    })?
                    .map_err(app_core::process::RuntimeTaskError::from)?
            })
            .await
            .map_err(app_core::process::RuntimeTaskError::from)?
    }
}
#[uniffi::export]
impl Session {
    // One argument per native port keeps every shell's call site explicit
    // about which ports it installs.
    #[allow(clippy::too_many_arguments)]
    #[uniffi::constructor]
    pub async fn open(
        config: SessionConfig,
        vault: Arc<dyn NativeVault>,
        browser: Option<Arc<dyn NativeBrowser>>,
        cloud: Option<Arc<dyn NativeCloud>>,
        web_cookies: Option<Arc<dyn NativeWebCookies>>,
        // iOS: Google sign-in in a web authentication session, with the
        // app's registered client.
        web_auth: Option<Arc<dyn NativeWebAuthSession>>,
        ios_google_client_id: Option<String>,
        // Android: the browser Core's loopback sign-in opens, and Drive's
        // tokens from the OS account.
        browser_opener: Option<Arc<dyn NativeBrowserOpener>>,
        drive_tokens: Option<Arc<dyn NativeDriveTokens>>,
    ) -> Result<Arc<Self>, SdkError> {
        // The first session installs Core's logger for the process; later
        // sessions find it in place, which is not an error.
        let _ = app_core::process::diagnostics::initialize();
        let data = PathBuf::from(&config.data_directory);
        let files = PathBuf::from(&config.files_directory);
        if !data.is_absolute() || !files.is_absolute() {
            return Err(SdkError::new(ErrorCode::InvalidInput, "SDK directories must be absolute"));
        }
        let owner = RuntimeOwner(Some(
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .map_err(|e| SdkError::new(ErrorCode::Internal, e))?,
        ));
        let handle = owner
            .0
            .as_ref()
            .ok_or_else(SdkError::closed)?
            .handle()
            .clone();
        let inner = handle
            .spawn(initialize(
                config,
                vault,
                browser,
                Ports {
                    cloud,
                    web_cookies,
                    web_auth,
                    ios_google_client_id,
                    browser_opener,
                    drive_tokens,
                },
            ))
            .await
            .map_err(app_core::process::RuntimeTaskError::from)??;
        Ok(Arc::new(Self {
            inner,
            runtime: Mutex::new(owner),
            #[cfg(any(target_os = "ios", target_os = "android"))]
            campus_job: Mutex::default(),
        }))
    }
    pub fn capabilities(&self) -> Result<Capabilities, SdkError> {
        self.inner.check_open()?;
        Ok(self.inner.capabilities.clone())
    }
    /// Subscribe first, then query; consume queued hints afterward.
    pub fn subscribe(&self) -> Result<Arc<Subscription>, SdkError> {
        let _open = self.inner.hold_open()?;
        self.inner.events.subscribe()
    }
    /// Applies one intent and answers what it changed and the commit
    /// sequence; a shell queries again what reads the changes.
    pub async fn commit(&self, intent: WorkspaceIntent) -> Result<WorkspaceCommit, SdkError> {
        self.run_blocking(move |inner| {
            project(inner.core.workspace.commit(project_input(intent)?)?)
        })
        .await
    }
    /// Current version of an answer's declared dependencies, including commits
    /// whose notifications are still queued. Reads only in-memory counters.
    pub fn read_version(&self, reads: Vec<WorkspaceChange>) -> Result<u64, SdkError> {
        let _open = self.inner.hold_open()?;
        let reads: Vec<app_core::store::WorkspaceChange> = project_input(reads)?;
        Ok(self.inner.core.store.read_version(&reads))
    }

    pub async fn schedule_query(
        &self,
        queries: Vec<WorkspaceQuery>,
    ) -> Result<ScheduleSnapshot, SdkError> {
        self.run_blocking(move |inner| {
            let snapshot = inner.core.schedule_query(project_input(queries)?)?;
            Ok(ScheduleSnapshot {
                values: project(snapshot.values)?,
                reads: project(snapshot.reads)?,
                seq: snapshot.seq,
                hashes: snapshot.hashes,
                valid_until: snapshot.valid_until,
            })
        })
        .await
    }

    pub async fn finder_query(&self, request: FinderRequest) -> Result<FinderPage, SdkError> {
        self.run_blocking(move |inner| project(inner.core.finder_query(project_input(request)?)?))
            .await
    }
    /// A lifecycle fact, network change, opened view or refresh button. Core
    /// decides what is due; this never waits for a read.
    pub fn sync_hint(&self, hint: Hint) -> Result<(), SdkError> {
        self.inner.check_open()?;
        self.inner.core.sync_hint(project_input(hint)?);
        Ok(())
    }
    /// The planner's current runs and sources; the same value every
    /// `sync-snapshot` event carries. Read it on start and after
    /// `StreamUpdate::SnapshotRequired`.
    pub async fn sync_snapshot(&self) -> Result<SyncSnapshot, SdkError> {
        self.run(|inner| async move { project(inner.core.sync_snapshot().await) })
            .await
    }

    pub async fn credential_status(&self) -> Result<SchoolCredentialStatus, SdkError> {
        self.run_blocking(|inner| project(inner.core.auth.status()?))
            .await
    }
    /// Settings' "Save and connect": Core signs in with the entered
    /// credentials and saves them only once the school accepts them. The
    /// outcome says what the Connect form shows.
    pub async fn connect_school(
        &self,
        profile: SchoolAuthProfile,
        credentials: SchoolCredentials,
    ) -> Result<SchoolConnectOutcome, SdkError> {
        self.run(move |inner| async move {
            let (profile, credentials) = (project_input(profile)?, project_input(credentials)?);
            project(inner.core.connect_school(profile, credentials).await?)
        })
        .await
    }
    /// The saved account's current App OTP for the settings dialog; `None`
    /// without one, or while the account is being signed out.
    pub async fn school_otp_code(&self) -> Result<Option<SchoolOtpCode>, SdkError> {
        self.run_blocking(|inner| project(inner.core.school_otp_code()?))
            .await
    }
    /// Forgets the account's credentials and signs it out of this device.
    /// Waits for Core's account barrier: in-flight reads stop, then the
    /// credentials, Core's session and the LMS token go, both accounts'
    /// school views close, and `NativeWebCookies::clear` removes every
    /// school website (the other account's web sign-in too; its next page
    /// gets its identity written again).
    pub async fn delete_credentials(&self, profile: SchoolAuthProfile) -> Result<(), SdkError> {
        self.run(move |inner| async move {
            inner
                .core
                .delete_credentials(project_input(profile)?)
                .await?;
            Ok(())
        })
        .await
    }

    pub async fn school_session(&self) -> Result<SchoolSessionSnapshot, SdkError> {
        self.run_blocking(|inner| project(inner.core.school_session()))
            .await
    }
    /// The person's Retry for a refused account: Core reads the saved
    /// credentials again and signs in once with them.
    pub async fn retry_school(
        &self,
        profile: SchoolAuthProfile,
    ) -> Result<SchoolSessionSnapshot, SdkError> {
        self.run(move |inner| async move {
            project(inner.core.retry_school(project_input(profile)?).await)
        })
        .await
    }
    /// Dispatch the UI intent in arrival order. Network and WebView work
    /// continue on their existing transports after this returns.
    pub fn open_school(
        &self,
        site: SchoolSite,
        surface: String,
        entry: SchoolWebEntry,
    ) -> Result<SchoolWebResult, SdkError> {
        self.inner.check_open()?;
        let browser = self.inner.core.school_browser()?;
        // A view passes through other sites' pages, so every site's styles
        // reach the browser before any opens.
        self.inner.core.apply_school_page_styles();
        project(browser.open(project_input(site)?, &surface, project_input(entry)?)?)
    }

    pub fn leave_school(&self, surface: String) -> Result<(), SdkError> {
        self.inner.check_open()?;
        self.inner.core.school_browser()?.leave(&surface)?;
        Ok(())
    }

    /// What the person chose in the OTP setup `id`; its next step arrives with
    /// the page.
    pub async fn school_otp_intent(
        &self,
        id: u64,
        intent: SchoolOtpIntent,
    ) -> Result<(), SdkError> {
        self.run_blocking(move |inner| {
            let browser = inner.core.school_browser()?;
            browser.school_otp_intent(id, project_input(intent)?)?;
            Ok(())
        })
        .await
    }
    /// The page the person sees of `site`. Read it after subscribing to
    /// events and keep the higher `revision` of it and `SchoolWebPage`.
    pub async fn school_web_page(&self, site: SchoolSite) -> Result<SchoolWebPage, SdkError> {
        self.run_blocking(move |inner| {
            project(inner.core.school_browser()?.page(project_input(site)?))
        })
        .await
    }
    /// The styles switch a school page shows (`SchoolWebPage::styles`):
    /// turns this device's styles for the site of the page in front on or off
    /// and reloads the open pages of that site. Answers the commit like
    /// `commit`; the page's new switch arrives as `SchoolWebPage`.
    pub async fn set_school_page_styles(
        &self,
        site: SchoolSite,
        on: bool,
    ) -> Result<WorkspaceCommit, SdkError> {
        self.run_blocking(move |inner| {
            project(
                inner
                    .core
                    .set_school_page_styles(project_input(site)?, on)?,
            )
        })
        .await
    }
    /// The OS is about to suspend the process: Core stops leasing new keys
    /// and ends a sign-in under way.
    pub fn suspend(&self) -> Result<(), SdkError> {
        self.hand_over(|inner| async move {
            inner.core.suspend().await;
            Ok(())
        })
    }

    /// The app is in front again.
    pub fn resume(&self) -> Result<(), SdkError> {
        self.hand_over(|inner| async move {
            inner.core.runtime.resume().await;
            if let Ok((sync, services)) = inner.cloud() {
                sync.resume(services.clone()).await?;
            }
            Ok(())
        })
    }
    /// When Core next has work: keep one timer for `at` and call
    /// `deadline_reached` with this revision when it fires; ask the OS for a
    /// background opportunity from `background`. Read it on start and after
    /// `StreamUpdate::SnapshotRequired`, and keep the higher revision of it
    /// and the `WakeDirective` events.
    pub fn wake_directive(&self) -> Result<WakeDirective, SdkError> {
        self.inner.check_open()?;
        project(self.inner.core.wake_directive())
    }
    /// The shell's timer for directive `revision` fired. Never waits.
    pub fn deadline_reached(&self, revision: u64) -> Result<(), SdkError> {
        self.inner.check_open()?;
        self.inner.core.deadline_reached(revision);
        Ok(())
    }
    /// One OS background opportunity (iOS BGTask, Android WorkManager),
    /// named `id`, of at most `budget_seconds`: Core reads what is due if
    /// `network` allows (signing in over HTTP when a session needs it),
    /// runs its local duties, and ends `finished` once all of it went quiet,
    /// or not when the budget ran out first. Cancelling it, or
    /// `end_background_opportunity`, ends it early: no new read starts and
    /// the reads it started stop, while local commits finish.
    pub fn begin_background_opportunity(
        &self,
        id: String,
        budget_seconds: u32,
        network: bool,
    ) -> Result<Arc<Operation>, SdkError> {
        self.start(true, move |inner, _, cancel| async move {
            let budget = std::time::Duration::from_secs(u64::from(budget_seconds));
            let core = &inner.core;
            let finished = tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    core.end_background_opportunity(&id, app_core::sync::OpportunityEnd::Expired);
                    false
                }
                quiet = core.background_opportunity(id.clone(), budget, network) => quiet,
            };
            Ok(OperationResult::BackgroundOpportunity { finished })
        })
    }
    /// The OS took opportunity `id`'s time back (its expiration handler).
    pub fn end_background_opportunity(&self, id: String) -> Result<(), SdkError> {
        self.inner
            .core
            .end_background_opportunity(&id, app_core::sync::OpportunityEnd::Expired);
        Ok(())
    }
    /// The person's own records as the text of a backup file.
    pub async fn export_backup(&self) -> Result<String, SdkError> {
        self.run_blocking(|inner| Ok(inner.backup.export()?)).await
    }
    /// Import a backup file: Core writes it as this device's newest edits and
    /// uploads it to every enabled cloud, where other devices merge it.
    pub async fn import_backup(&self, document: JsonValue) -> Result<(), SdkError> {
        self.run(move |inner| async move {
            let services = inner.sync_services.clone();
            inner.sync.restore_document(services, document.0).await?;
            Ok(())
        })
        .await
    }

    pub async fn cloud_state(&self) -> Result<SyncState, SdkError> {
        self.run_blocking(|inner| {
            let (sync, _) = inner.cloud()?;
            project(sync.state()?)
        })
        .await
    }

    pub async fn sync_cloud(&self, direction: Direction) -> Result<SyncState, SdkError> {
        self.run(move |inner| async move {
            let (sync, services) = inner.cloud()?;
            let direction = project_input(direction)?;
            project(sync.sync(services.clone(), direction).await?)
        })
        .await
    }
    /// Core signs in to Drive before turning it on (a web session on iOS,
    /// the account prompt on Android).
    pub async fn set_cloud_enabled(
        &self,
        provider: CloudProvider,
        enabled: bool,
    ) -> Result<SyncState, SdkError> {
        self.run(move |inner| async move {
            let (sync, services) = inner.cloud()?;
            if enabled && matches!(provider, CloudProvider::GoogleDrive) && inner.drive.is_none() {
                return Err(unavailable("Google Drive"));
            }
            let provider = project_input(provider)?;
            let sign_in = DriveSignIn(inner.drive.as_ref(), &inner.closed);
            let state = sync.set_enabled(services.clone(), provider, enabled, &sign_in);
            project(state.await?)
        })
        .await
    }
    pub async fn shutdown(&self) -> Result<(), SdkError> {
        self.shutdown_with_timeout(std::time::Duration::from_secs(15))
            .await
    }
}
pub(crate) fn unavailable(name: &str) -> SdkError {
    SdkError::new(ErrorCode::Unavailable, format!("{name} is not installed"))
}
fn ocr_available() -> bool {
    #[cfg(feature = "ocr")]
    {
        tool_matrix::available()
    }
    #[cfg(not(feature = "ocr"))]
    {
        false
    }
}

/// The optional native ports a shell passed to `Session::open`.
struct Ports {
    cloud: Option<Arc<dyn NativeCloud>>,
    web_cookies: Option<Arc<dyn NativeWebCookies>>,
    web_auth: Option<Arc<dyn NativeWebAuthSession>>,
    ios_google_client_id: Option<String>,
    browser_opener: Option<Arc<dyn NativeBrowserOpener>>,
    drive_tokens: Option<Arc<dyn NativeDriveTokens>>,
}

async fn initialize(
    config: SessionConfig,
    vault: Arc<dyn NativeVault>,
    browser: Option<Arc<dyn NativeBrowser>>,
    ports: Ports,
) -> Result<Arc<Inner>, SdkError> {
    let Ports {
        cloud,
        web_cookies,
        web_auth,
        ios_google_client_id,
        browser_opener,
        drive_tokens,
    } = ports;
    let data = PathBuf::from(&config.data_directory);
    let files = PathBuf::from(&config.files_directory);
    // Each target takes the ports its sign-in uses; the others go unused.
    #[cfg(all(not(feature = "demo"), target_os = "ios"))]
    let exam_sign_in = crate::exam_share::sign_in(web_auth.clone(), ios_google_client_id.clone());
    #[cfg(all(not(feature = "demo"), not(target_os = "ios")))]
    let exam_sign_in = crate::exam_share::sign_in(browser_opener);
    #[cfg(target_os = "ios")]
    let drive = {
        let _ = (browser_opener, drive_tokens);
        DriveAuth::new(vault.clone(), web_auth, ios_google_client_id)?
    };
    #[cfg(not(target_os = "ios"))]
    let drive = {
        let _ = (web_auth, ios_google_client_id);
        #[cfg(feature = "demo")]
        let _ = browser_opener;
        DriveAuth::new(vault.clone(), drive_tokens)
    };
    // The demo scene's fictional workspace never reaches a cloud: no store,
    // so it supports no provider.
    #[cfg(feature = "demo")]
    let (cloud, drive): (Option<Arc<dyn NativeCloud>>, Option<DriveAuth>) = {
        let _ = (cloud, drive);
        (None, None)
    };
    let capabilities = Capabilities {
        school_browser: browser.is_some(),
        cloud: cloud.is_some() || drive.is_some(),
        ocr: ocr_available(),
    };
    let initial_network: app_core::sync::Network = project_input(config.initial_network)?;
    #[cfg(not(feature = "demo"))]
    let exam_vault = Arc::new(crate::ports::Vault(vault.clone()));
    let credential_vault = crate::ports::Vault(vault.clone());
    let clouds = Clouds {
        offered: config.cloud_providers,
        authorized: config.authorized_cloud_providers,
        has_icloud: cloud.is_some(),
        drive: drive.clone(),
    };
    let (store, auth, sync) =
        tokio::task::spawn_blocking(move || open_storage(&data, vault, clouds))
            .await
            .map_err(app_core::process::RuntimeTaskError::from)??;

    let events = Events::new();
    app_core::updates::set_app_version(&config.app_version);
    let core = Arc::new(Core::with_events(store, auth, events.clone()));
    #[cfg(not(feature = "demo"))]
    core.open_exam_share(exam_vault, exam_sign_in, config.app_version.clone());
    if let Some(web_cookies) = web_cookies {
        core.attach_web_cookies(Arc::new(crate::ports::WebCookies(web_cookies)));
    }
    let browser_shutdown_error = if let Some(native) = browser {
        let browser = Arc::new(Browser::new(native));
        let errors = browser.shutdown_error.clone();
        core.attach_school_browser(browser)?;
        Some(errors)
    } else {
        None
    };
    core.course_files.start(files)?;
    let backup = BackupService::new(core.store.clone());
    core.runtime.attach_cloud(sync.clone())?;
    let transport: Arc<dyn app_core::ports::CloudTransport> = if cloud.is_some() || drive.is_some()
    {
        Arc::new(cloud_stores(cloud, drive.clone(), config.device_name.clone())?)
    } else {
        Arc::new(NoCloud)
    };
    let sync_services = CloudServices {
        backup: backup.clone(),
        transport,
        events: app_core::events::cloud_events(events.clone()),
    };
    let inner = Arc::new(Inner {
        app_version: if config.app_version.is_empty() {
            "0.0.0".into()
        } else {
            config.app_version
        },
        core,
        events,
        tasks: RuntimeTasks::default(),
        handle: Handle::current(),
        gate: Mutex::new(false),
        next_operation: AtomicU64::new(1),
        operations: Mutex::new(HashMap::new()),
        shutdown: tokio::sync::Mutex::new(false),
        closed: CancellationToken::new(),
        backup,
        sync,
        sync_services,
        drive,
        credential_vault,
        capabilities,
        browser_shutdown_error,
        #[cfg(feature = "ocr")]
        matrix: Arc::new(tool_matrix::MatrixCameraDriver::new(tool_matrix::matrix_vision())),
    });
    // Before the runtime starts syncing: the scene is in place by the first
    // read.
    #[cfg(feature = "demo")]
    seed_demo_scene(inner.core.clone()).await?;
    // Core's deadline duties use these ports from now on.
    inner.core.attach_ports(app_core::ports::PlatformPorts {
        notifications: None,
        cloud: inner
            .capabilities
            .cloud
            .then(|| inner.sync_services.clone()),
    });
    // Set all startup facts before entering the runtime's planner driver.
    if config.start_suspended {
        inner.core.prepare_background_start();
    }
    inner
        .core
        .sync_hint(app_core::sync::Hint::Network { network: initial_network });
    inner.core.start(&Handle::current())?;
    Ok(inner)
}

/// The clouds a shell's build offers, and which of their stores it brought.
struct Clouds {
    offered: Vec<CloudProvider>,
    authorized: Vec<CloudProvider>,
    has_icloud: bool,
    drive: Option<DriveAuth>,
}

impl Clouds {
    /// Opens the sync journal with the providers that can run here.
    fn open_journal(self, path: PathBuf) -> Result<CloudSync, SdkError> {
        use app_core::cloud::CloudProvider::{self, GoogleDrive, Icloud};
        // A provider runs only with its store: iCloud needs `NativeCloud`,
        // Drive a Drive port.
        let has_store = |provider: &CloudProvider| match provider {
            Icloud => self.has_icloud,
            GoogleDrive => self.drive.is_some(),
        };
        let mut supported: Vec<CloudProvider> = project_input(self.offered)?;
        supported.retain(has_store);
        // Core reads Drive's saved authorization itself.
        let mut authorized: Vec<CloudProvider> = project_input(self.authorized)?;
        authorized.retain(|provider| *provider != GoogleDrive && has_store(provider));
        if let Some(drive) = &self.drive {
            if drive.authorized()? {
                authorized.push(GoogleDrive);
            }
        }
        Ok(CloudSync::new(path, &supported, &authorized)?)
    }
}

/// Opens what this device keeps: the store, the school accounts and the sync
/// journal. Blocking.
fn open_storage(
    data: &Path,
    vault: Arc<dyn NativeVault>,
    clouds: Clouds,
) -> Result<(DataStore, Arc<SchoolAuthService>, CloudSync), SdkError> {
    let (store, _) = DataStore::initialize_dir(data.to_path_buf())?;
    // The demo scene's school accounts live in memory only.
    #[cfg(feature = "demo")]
    let auth = {
        let _ = vault;
        SchoolAuthService::demo()?
    };
    #[cfg(not(feature = "demo"))]
    let auth = SchoolAuthService::with_status_cache(
        Vault(vault),
        data.join(app_core::school::STATUS_FILE),
    );
    let sync = clouds.open_journal(data.join("cloud-sync-state.sqlite"))?;
    Ok((store, Arc::new(auth), sync))
}

#[cfg(feature = "demo")]
async fn seed_demo_scene(core: Arc<Core>) -> Result<(), SdkError> {
    tokio::task::spawn_blocking(move || app_core::demo::seed(&core))
        .await
        .map_err(app_core::process::RuntimeTaskError::from)?
        .map_err(|detail| SdkError::new(ErrorCode::Internal, format!("demo scene: {detail}")))
}
