//! Desktop download, signature verification and installation of releases selected by Core.
use crate::{core_ports, failed, CommandError};
use app_core::{
    error::{CoreFailure, ErrorCode},
    updates::{AppUpdate, InstallPhase, InstallRecord, LastInstall},
};
use serde::Serialize;
use std::sync::Mutex;
#[cfg(not(feature = "demo"))]
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::Update;
#[cfg(not(feature = "demo"))]
use tauri_plugin_updater::UpdaterExt;

#[cfg(not(feature = "demo"))]
const DOWNLOADS: &str = "/isct-companion/isct-companion/releases/download/";
const RELEASES: &str = "https://github.com/isct-companion/isct-companion/releases/latest";
const INSTALL_RECORD: &str = "updater-install-result.json";
const STATUS_EVENT: &str = "app-update-status";
// A whole-request timeout would cut off a large installer on a slow link, so
// the download only fails once no bytes have arrived for this long.
#[cfg(not(feature = "demo"))]
const DOWNLOAD_STALL: Duration = Duration::from_secs(60);
#[cfg(not(feature = "demo"))]
const PROGRESS_EVERY: Duration = Duration::from_millis(250);

#[cfg(not(feature = "demo"))]
struct UpdateSource {
    manifest: String,
    fixture_origin: Option<reqwest::Url>,
}
#[cfg(not(feature = "demo"))]
impl UpdateSource {
    fn current(app: &AppHandle) -> Result<Self, CommandError> {
        Ok(match fixture_origin(app)? {
            Some(url) => Self {
                manifest: url
                    .join("latest.json")
                    .map_err(failed(ErrorCode::UpdateFailed))?
                    .to_string(),
                fixture_origin: Some(url),
            },
            None => Self {
                manifest: app_core::updates::DESKTOP_LISTING.into(),
                fixture_origin: None,
            },
        })
    }
    fn approves(&self, url: &reqwest::Url) -> bool {
        if let Some(origin) = &self.fixture_origin {
            return url.origin() == origin.origin() && url.path().starts_with("/bundles/");
        }
        url.scheme() == "https"
            && url.host_str() == Some("github.com")
            && url.path().starts_with(DOWNLOADS)
    }
}

/// Manual native verification uses signed fixtures on loopback. This override
/// is absent from release builds; the signature check is shared.
#[cfg(not(feature = "demo"))]
fn fixture_origin(_app: &AppHandle) -> Result<Option<reqwest::Url>, CommandError> {
    #[cfg(debug_assertions)]
    if let Some(origin) = _app
        .config()
        .plugins
        .0
        .get("updater-test-fixture")
        .and_then(|config| config.get("origin"))
        .and_then(serde_json::Value::as_str)
    {
        let url = reqwest::Url::parse(origin).map_err(failed(ErrorCode::UpdateFailed))?;
        if url.scheme() != "http"
            || url.host_str() != Some("127.0.0.1")
            || url.port().is_none()
            || url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(refused("the updater fixture must use a loopback HTTP origin"));
        }
        return Ok(Some(url));
    }
    Ok(None)
}

pub(crate) fn start(app: &AppHandle, core: &app_core::Core) {
    #[cfg(all(debug_assertions, not(feature = "demo")))]
    match UpdateSource::current(app) {
        Ok(source) if source.fixture_origin.is_some() => {
            core.use_app_update_fixture(source.manifest);
        }
        // A bad fixture origin is already in the log.
        Ok(_) | Err(_) => {}
    }
    core.start_app_updates(app.package_info().version.to_string());
}

fn public_key(app: &AppHandle) -> Option<String> {
    // `tauri dev` runs a bare binary from target/, not an installed bundle: the
    // macOS installer would replace that binary's folder. Link to releases.
    if cfg!(dev) {
        return None;
    }
    app.config()
        .plugins
        .0
        .get("updater")
        .and_then(|config| config.get("pubkey"))
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|key| !key.is_empty())
        .map(str::to_owned)
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum UpdatePhase {
    #[default]
    Idle,
    /// A check the person started found the running version current.
    Current,
    Available,
    Downloading,
    Ready,
    Error,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UpdateStatus {
    phase: UpdatePhase,
    version: Option<String>,
    /// Why `phase` is `Error`.
    failure: Option<CoreFailure>,
    release_url: &'static str,
    signed_updates: bool,
    progress: Option<DownloadProgress>,
    last_install: Option<LastInstall>,
    /// Whether Core offers this version in the update prompt; kept while it
    /// downloads and waits to install.
    prompt: bool,
    /// The changes `version`'s release notes list, which the prompt shows
    /// (Core's `AppRelease::notes`); empty when they could not be read.
    notes: Vec<String>,
}
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DownloadProgress {
    downloaded: u64,
    total: Option<u64>,
}
impl Default for UpdateStatus {
    fn default() -> Self {
        Self {
            phase: UpdatePhase::default(),
            version: None,
            failure: None,
            release_url: RELEASES,
            signed_updates: false,
            progress: None,
            last_install: None,
            prompt: false,
            notes: Vec::new(),
        }
    }
}
#[derive(Default)]
struct NativeState {
    status: UpdateStatus,
    pending: Option<(Update, Vec<u8>)>,
    install_requested: bool,
}
#[derive(Default)]
pub(crate) struct DesktopUpdates {
    state: Mutex<NativeState>,
    #[cfg(not(feature = "demo"))]
    download: tokio::sync::Mutex<()>,
}
pub(crate) fn snapshot(app: &AppHandle) -> Result<UpdateStatus, CommandError> {
    app.state::<DesktopUpdates>()
        .state
        .lock()
        .map(|s| {
            let mut status = s.status.clone();
            status.signed_updates = public_key(app).is_some();
            status
        })
        .map_err(failed(ErrorCode::Internal))
}
impl UpdateStatus {
    /// A download runs or waits to install, which a check does not replace.
    fn holds_download(&self) -> bool {
        matches!(self.phase, UpdatePhase::Downloading | UpdatePhase::Ready)
    }

    fn set_phase(
        &mut self,
        phase: UpdatePhase,
        version: Option<String>,
        failure: Option<CoreFailure>,
    ) {
        self.phase = phase;
        if self.version != version {
            self.notes = Vec::new();
        }
        self.version = version;
        self.failure = failure;
        self.progress = None;
        if phase == UpdatePhase::Error {
            self.prompt = false;
        }
    }
}

/// Publish the completed transition in the same order as the native state changes.
fn change(
    app: &AppHandle,
    apply: impl FnOnce(&mut UpdateStatus) -> bool,
) -> Result<bool, CommandError> {
    let updates = app.state::<DesktopUpdates>();
    let mut state = updates.state.lock().map_err(failed(ErrorCode::Internal))?;
    if !apply(&mut state.status) {
        return Ok(false);
    }
    state.status.signed_updates = public_key(app).is_some();
    publish(app, &state.status);
    Ok(true)
}

fn publish(app: &AppHandle, status: &UpdateStatus) {
    if let Err(error) = app.emit_to("main", STATUS_EVENT, status) {
        log::warn!("[updater] status was not delivered: {error}");
    }
}

fn refused(why: &str) -> CommandError {
    CommandError::new(ErrorCode::UpdateFailed, why)
}

/// The updater's own failure: out of reach, or an update it refused.
#[cfg(not(feature = "demo"))]
fn updater(error: tauri_plugin_updater::Error) -> CommandError {
    use tauri_plugin_updater::Error;
    let code = match &error {
        Error::Reqwest(_) | Error::Network(_) => ErrorCode::Network,
        _ => ErrorCode::UpdateFailed,
    };
    CommandError::new(code, error)
}

#[cfg(not(feature = "demo"))]
async fn download_verified(app: &AppHandle, update: &mut Update) -> Result<Vec<u8>, CommandError> {
    update.timeout = None;
    let mut downloaded = 0;
    let mut told: Option<Instant> = None;
    update
        .download(
            |chunk, total| {
                downloaded += chunk as u64;
                let now = Instant::now();
                let done = total.is_some_and(|total| downloaded >= total);
                if done || told.is_none_or(|at| now.duration_since(at) >= PROGRESS_EVERY) {
                    told = Some(now);
                    let _ = change(app, |status| {
                        status.progress = Some(DownloadProgress { downloaded, total });
                        true
                    });
                }
            },
            || {},
        )
        .await
        .map_err(updater)
}

pub(crate) fn found(app: &AppHandle, update: AppUpdate) {
    let release = update.release;
    let changed = change(app, |status| {
        if status.holds_download() {
            return false;
        }
        if let Some(release) = &release {
            status.set_phase(UpdatePhase::Available, Some(release.version.clone()), None);
            status.notes = release.notes.clone();
        } else {
            // A failed check the person started keeps the reason `check` gave.
            let (phase, failure) = if update.check_failed {
                (UpdatePhase::Error, status.failure.clone())
            } else if update.up_to_date {
                (UpdatePhase::Current, None)
            } else {
                (UpdatePhase::Idle, None)
            };
            status.set_phase(phase, None, failure);
        }
        status.prompt = update.prompt;
        true
    });
    if !matches!(changed, Ok(true)) {
        return;
    }
    #[cfg(not(feature = "demo"))]
    let Some(release) = release
    else {
        return;
    };
    #[cfg(not(feature = "demo"))]
    if core_ports::core(app)
        .store
        .load_fields(&[])
        .is_ok_and(|workspace| app_core::updates::automatic_updates(&workspace.settings))
    {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            // A failure is logged and shown by the status.
            let _ = download(app, release.version).await;
        });
    }
}

/// The person closed the prompt without choosing.
pub(crate) fn set_aside(app: &AppHandle, version: String) -> Result<(), CommandError> {
    core_ports::core(app).set_app_update_aside(version)?;
    // Core's event does not reach a download in progress or waiting to install.
    change(app, |status| std::mem::take(&mut status.prompt))?;
    Ok(())
}

pub(crate) async fn check(app: AppHandle) -> Result<(), CommandError> {
    if let Err(error) = core_ports::core(&app).check_app_update().await {
        let failure = CoreFailure::report(&error);
        change(&app, |status| {
            if status.holds_download() {
                return false;
            }
            status.set_phase(UpdatePhase::Error, None, Some(failure));
            true
        })?;
    }
    Ok(())
}

#[cfg(feature = "demo")]
pub(crate) async fn download(_app: AppHandle, _version: String) -> Result<bool, CommandError> {
    Ok(false)
}

/// Fetches the signed manifest for `version`, the release Core found, and
/// downloads and verifies its bundle, ready to install on exit.
#[cfg(not(feature = "demo"))]
pub(crate) async fn download(app: AppHandle, version: String) -> Result<bool, CommandError> {
    let updates = app.state::<DesktopUpdates>();
    let claim = updates.download.try_lock();
    let current = snapshot(&app)?;
    if current.phase == UpdatePhase::Ready {
        return Ok(current.version.as_ref() == Some(&version));
    }
    let Ok(_download) = claim else {
        return Ok(false);
    };
    let result = async {
        let mut update = signed_update(&app, &version).await?;
        change(&app, |status| {
            status.set_phase(UpdatePhase::Downloading, Some(version.clone()), None);
            true
        })?;
        let bytes = download_verified(&app, &mut update).await?;
        updates
            .state
            .lock()
            .map_err(failed(ErrorCode::Internal))?
            .pending = Some((update, bytes));
        change(&app, |status| {
            status.set_phase(UpdatePhase::Ready, Some(version.clone()), None);
            true
        })
    }
    .await;
    match result {
        Ok(status) => Ok(status),
        Err(error) => {
            change(&app, |status| {
                status.set_phase(UpdatePhase::Error, Some(version), Some(error.failure().clone()));
                true
            })?;
            Err(error)
        }
    }
}

/// The update the signed manifest offers, when it is `version` from the
/// project's own downloads.
#[cfg(not(feature = "demo"))]
async fn signed_update(app: &AppHandle, version: &str) -> Result<Update, CommandError> {
    let source = UpdateSource::current(app)?;
    let public_key =
        public_key(app).ok_or_else(|| refused("this build installs no signed updates"))?;
    let manifest = source
        .manifest
        .parse()
        .map_err(failed(ErrorCode::UpdateFailed))?;
    let update = app
        .updater_builder()
        .pubkey(public_key)
        .endpoints(vec![manifest])
        .map_err(updater)?
        .timeout(Duration::from_secs(30))
        .configure_client(|client| {
            client
                .connect_timeout(DOWNLOAD_STALL)
                .read_timeout(DOWNLOAD_STALL)
        })
        .build()
        .map_err(updater)?
        .check()
        .await
        .map_err(updater)?
        .ok_or_else(|| refused("the signed manifest offers no update"))?;
    if update.version != version.trim_start_matches('v') {
        return Err(refused("the signed manifest is for a different version"));
    }
    if !source.approves(&update.download_url) {
        return Err(refused("the update download source is not approved"));
    }
    Ok(update)
}

pub(crate) fn request_install(app: &AppHandle, version: Option<&str>) -> Result<(), CommandError> {
    let updates = app.state::<DesktopUpdates>();
    let mut state = updates.state.lock().map_err(failed(ErrorCode::Internal))?;
    if state.pending.is_none()
        || version.is_some_and(|version| state.status.version.as_deref() != Some(version))
    {
        return Err(refused("no verified update is ready"));
    }
    state.install_requested = true;
    drop(state);
    // Exit goes through the application's existing owned shutdown and save path.
    app.exit(0);
    Ok(())
}

pub(crate) fn install_on_exit(app: &AppHandle) {
    let automatic = core_ports::core(app)
        .store
        .load_fields(&[])
        .map(|w| app_core::updates::automatic_updates(&w.settings))
        .unwrap_or(false);
    let updates = app.state::<DesktopUpdates>();
    let pending = updates.state.lock().ok().and_then(|mut s| {
        if automatic || s.install_requested {
            s.pending.take()
        } else {
            None
        }
    });
    if let Some((update, bytes)) = pending {
        record_install(app, InstallPhase::Installing, &update.version);
        match update.install(bytes) {
            Ok(()) => record_install(app, InstallPhase::Installed, &update.version),
            Err(error) => {
                record_install(app, InstallPhase::Error, &update.version);
                log::error!("[updater] installation failed: {error}");
            }
        }
    }
}

fn record_install(app: &AppHandle, phase: InstallPhase, version: &str) {
    let record = InstallRecord {
        phase,
        version: version.into(),
        at: app_core::process::clock::now().to_rfc3339(),
    };
    let written = app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())
        .and_then(|directory| {
            let json = serde_json::to_string(&record).map_err(|e| e.to_string())?;
            std::fs::write(directory.join(INSTALL_RECORD), json).map_err(|e| e.to_string())
        });
    if let Err(error) = written {
        log::error!("[updater] could not record installation result: {error}");
    }
}

/// Reads the record the previous run left before exiting into its installer,
/// so this launch can say whether that install took effect. It is shown once.
pub(crate) fn load_last_install(app: &AppHandle) {
    let Ok(path) = app.path().app_data_dir().map(|d| d.join(INSTALL_RECORD)) else {
        return;
    };
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return;
    };
    if let Err(error) = std::fs::remove_file(&path) {
        log::error!("[updater] could not clear installation result: {error}");
    }
    let running = app.package_info().version.to_string();
    let last = serde_json::from_str::<InstallRecord>(&raw)
        .map_err(|e| e.to_string())
        .and_then(|record| {
            app_core::updates::last_install(&record, &running).map_err(|e| e.to_string())
        });
    match last {
        Ok(last) => {
            if !matches!(last, LastInstall::Installed { .. }) {
                log::error!("[updater] previous installation did not take effect: {last:?}");
            }
            if let Ok(mut state) = app.state::<DesktopUpdates>().state.lock() {
                state.status.last_install = Some(last);
            }
        }
        Err(error) => log::error!("[updater] unreadable installation result: {error}"),
    }
}
