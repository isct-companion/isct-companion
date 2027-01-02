//! Opening Core over the app's folders with what the shell brings.
use super::{Capabilities, Inner, RuntimeOwner, Session};
use crate::{
    events::Events,
    json::project_input,
    matrix::ocr_available,
    ports::{
        cloud_stores, Browser, DriveAuth, NativeBrowser, NativeVault, NativeWebCookies, NoCloud,
        PlatformPorts, Vault, WebCookies,
    },
    types::{CloudProvider, ErrorCode, SyncNetwork},
    SdkError,
};
use app_core::{
    cloud::CloudSync,
    ports::{CloudServices, CloudTransport},
    process::{RuntimeTaskError, RuntimeTasks},
    school::SchoolAuthService,
    store::{BackupService, DataStore},
    sync, Core,
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{atomic::AtomicU64, Arc, Mutex},
};
use tokio::runtime::Handle;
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

#[uniffi::export]
impl Session {
    /// Opens Core over the app's folders with what the system lends it: the
    /// secret vault, the school's web views and their cookies, and `platform`.
    #[uniffi::constructor]
    pub async fn open(
        config: SessionConfig,
        vault: Arc<dyn NativeVault>,
        browser: Option<Arc<dyn NativeBrowser>>,
        web_cookies: Option<Arc<dyn NativeWebCookies>>,
        platform: PlatformPorts,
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
                .map_err(|error| SdkError::new(ErrorCode::Internal, error))?,
        ));
        let handle = owner
            .0
            .as_ref()
            .ok_or_else(SdkError::closed)?
            .handle()
            .clone();
        let inner = handle
            .spawn(initialize(config, vault, browser, web_cookies, platform))
            .await
            .map_err(RuntimeTaskError::from)??;
        Ok(Arc::new(Self {
            inner,
            runtime: Mutex::new(owner),
            #[cfg(any(target_os = "ios", target_os = "android"))]
            campus_job: Mutex::default(),
        }))
    }
}

/// Opens what the device keeps, connects Core to the ports, then starts it.
async fn initialize(
    config: SessionConfig,
    vault: Arc<dyn NativeVault>,
    browser: Option<Arc<dyn NativeBrowser>>,
    web_cookies: Option<Arc<dyn NativeWebCookies>>,
    platform: PlatformPorts,
) -> Result<Arc<Inner>, SdkError> {
    let data = PathBuf::from(&config.data_directory);
    let files = PathBuf::from(&config.files_directory);
    let platform = platform.connect(&vault)?;
    let (cloud, drive) = (platform.cloud, platform.drive);

    let capabilities = Capabilities {
        school_browser: browser.is_some(),
        cloud: cloud.is_some() || drive.is_some(),
        ocr: ocr_available(),
    };
    let initial_network: sync::Network = project_input(config.initial_network)?;
    #[cfg(not(feature = "demo"))]
    let exam_vault = Arc::new(Vault(vault.clone()));
    let credential_vault = Vault(vault.clone());
    let clouds = Clouds {
        offered: config.cloud_providers,
        authorized: config.authorized_cloud_providers,
        has_icloud: cloud.is_some(),
        drive: drive.clone(),
    };

    let (store, auth, journal) =
        tokio::task::spawn_blocking(move || open_storage(&data, vault, clouds))
            .await
            .map_err(RuntimeTaskError::from)??;

    let events = Events::new();
    app_core::updates::set_app_version(&config.app_version);
    let core = Arc::new(Core::with_events(store, auth, events.clone()));
    #[cfg(not(feature = "demo"))]
    core.open_exam_share(exam_vault, platform.exam_sign_in, config.app_version.clone());
    if let Some(web_cookies) = web_cookies {
        core.attach_web_cookies(Arc::new(WebCookies(web_cookies)));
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
    core.runtime.attach_cloud(journal.clone())?;
    let transport: Arc<dyn CloudTransport> = if cloud.is_some() || drive.is_some() {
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
        lifecycle_tail: Mutex::new(None),
        next_operation: AtomicU64::new(1),
        operations: Mutex::new(HashMap::new()),
        shutdown: tokio::sync::Mutex::new(false),
        closed: CancellationToken::new(),
        backup,
        sync: journal,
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
        .sync_hint(sync::Hint::Network { network: initial_network });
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
    let journal = clouds.open_journal(data.join("cloud-sync-state.sqlite"))?;
    Ok((store, Arc::new(auth), journal))
}

#[cfg(feature = "demo")]
async fn seed_demo_scene(core: Arc<Core>) -> Result<(), SdkError> {
    tokio::task::spawn_blocking(move || app_core::demo::seed(&core))
        .await
        .map_err(RuntimeTaskError::from)?
        .map_err(|detail| SdkError::new(ErrorCode::Internal, format!("demo scene: {detail}")))
}
