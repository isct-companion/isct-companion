//! Native updater port. Core checks for a newer release on its own
//! schedule (`app_updates::UpdateChecks`) and decides version ordering, the
//! automatic preference and which version the update prompt offers; Tauri
//! fetches the signed manifest, verifies and downloads the bundle, and
//! installs it. Every change of phase or progress reaches the webview as
//! `app-update-status`.
use crate::core_ports;
use app_core::app_updates::{AppUpdate, InstallPhase, InstallRecord, LastInstall};
use serde::Serialize;
use std::sync::Mutex;
#[cfg(not(feature = "demo"))]
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::Update;
#[cfg(not(feature = "demo"))]
use tauri_plugin_updater::UpdaterExt;

#[cfg(not(feature = "demo"))]
const REPOSITORY: &str = "isct-companion/isct-companion";
const RELEASES: &str = "https://github.com/isct-companion/isct-companion/releases/latest";
const INSTALL_RECORD: &str = "updater-install-result.json";
const STATUS_EVENT: &str = "app-update-status";
// A whole-request timeout would cut off a large installer on a slow link, so
// the download only fails once no bytes have arrived for this long.
#[cfg(not(feature = "demo"))]
const DOWNLOAD_STALL: Duration = Duration::from_secs(60);
/// Download progress reaches the webview at most this often.
#[cfg(not(feature = "demo"))]
const PROGRESS_EVERY: Duration = Duration::from_millis(250);

#[cfg(not(feature = "demo"))]
struct UpdateSource {
    manifest: String,
    fixture_origin: Option<reqwest::Url>,
}
#[cfg(not(feature = "demo"))]
impl UpdateSource {
    fn current(app: &AppHandle) -> Result<Self, String> {
        Ok(match fixture_origin(app)? {
            Some(url) => Self {
                manifest: url
                    .join("latest.json")
                    .map_err(|e| e.to_string())?
                    .to_string(),
                fixture_origin: Some(url),
            },
            None => Self {
                manifest: format!(
                    "https://github.com/{REPOSITORY}/releases/latest/download/latest.json"
                ),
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
            && url
                .path()
                .starts_with(&format!("/{REPOSITORY}/releases/download/"))
    }
}

/// Manual native verification uses signed fixtures on loopback. This override
/// is absent from release builds; the signature check is shared.
#[cfg(not(feature = "demo"))]
fn fixture_origin(_app: &AppHandle) -> Result<Option<reqwest::Url>, String> {
    #[cfg(debug_assertions)]
    if let Some(origin) = _app
        .config()
        .plugins
        .0
        .get("updater-test-fixture")
        .and_then(|config| config.get("origin"))
        .and_then(serde_json::Value::as_str)
    {
        let url = reqwest::Url::parse(origin).map_err(|e| e.to_string())?;
        if url.scheme() != "http"
            || url.host_str() != Some("127.0.0.1")
            || url.port().is_none()
            || url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err("The updater fixture must use a loopback HTTP origin.".into());
        }
        return Ok(Some(url));
    }
    Ok(None)
}

/// Starts Core's checks for the running version; a debug build with a
/// loopback fixture has Core read its release record instead of GitHub's.
pub(crate) fn start(app: &AppHandle, core: &app_core::Core) {
    #[cfg(all(debug_assertions, not(feature = "demo")))]
    match fixture_origin(app).and_then(|origin| {
        origin
            .map(|url| url.join("release.json").map_err(|e| e.to_string()))
            .transpose()
    }) {
        Ok(Some(release)) => core.use_app_update_fixture(release.to_string()),
        Ok(None) => {}
        Err(error) => log::error!("[updater] {error}"),
    }
    core.start_app_updates(app.package_info().version.to_string());
    if let Ok(update) = core.app_update() {
        found(app, update, false);
    }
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

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UpdateStatus {
    phase: &'static str,
    version: Option<String>,
    message: Option<String>,
    release_url: &'static str,
    signed_updates: bool,
    progress: Option<DownloadProgress>,
    last_install: Option<LastInstall>,
    /// Whether Core offers this version in the update prompt
    /// (`app_updates::prompts`); kept while it downloads and waits to install.
    prompt: bool,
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
            phase: "idle",
            version: None,
            message: None,
            release_url: RELEASES,
            signed_updates: false,
            progress: None,
            last_install: None,
            prompt: false,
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
    busy: AtomicBool,
}
#[cfg(not(feature = "demo"))]
struct Busy<'a>(&'a AtomicBool);
#[cfg(not(feature = "demo"))]
impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

pub(crate) fn snapshot(app: &AppHandle) -> Result<UpdateStatus, String> {
    app.state::<DesktopUpdates>()
        .state
        .lock()
        .map(|s| {
            let mut status = s.status.clone();
            status.signed_updates = public_key(app).is_some();
            status
        })
        .map_err(|_| "Update state is unavailable.".into())
}
fn phase(
    app: &AppHandle,
    phase: &'static str,
    version: Option<String>,
    message: Option<String>,
) -> Result<UpdateStatus, String> {
    let updates = app.state::<DesktopUpdates>();
    let mut state = updates
        .state
        .lock()
        .map_err(|_| "Update state is unavailable.")?;
    state.status.signed_updates = public_key(app).is_some();
    state.status.phase = phase;
    state.status.version = version;
    state.status.message = message;
    state.status.progress = None;
    if !matches!(phase, "available" | "downloading" | "ready") {
        state.status.prompt = false;
    }
    let status = state.status.clone();
    drop(state);
    publish(app, &status);
    Ok(status)
}

/// The status as the webview hears it without asking.
fn publish(app: &AppHandle, status: &UpdateStatus) {
    if let Err(error) = app.emit_to("main", STATUS_EVENT, status) {
        log::warn!("[updater] status was not delivered: {error}");
    }
}

#[cfg(not(feature = "demo"))]
async fn download_verified(app: &AppHandle, update: &mut Update) -> Result<Vec<u8>, String> {
    update.timeout = None;
    let started = Instant::now();
    let last_chunk = Arc::new(Mutex::new(started));
    let progress_app = app.clone();
    let progress_chunk = last_chunk.clone();
    let mut downloaded = 0u64;
    let mut told: Option<Instant> = None;
    let transfer = update.download(
        move |chunk, total| {
            downloaded = downloaded.saturating_add(chunk as u64);
            let now = Instant::now();
            if let Ok(mut last) = progress_chunk.lock() {
                *last = now;
            }
            let status = progress_app
                .state::<DesktopUpdates>()
                .state
                .lock()
                .ok()
                .map(|mut state| {
                    state.status.progress = Some(DownloadProgress { downloaded, total });
                    state.status.clone()
                });
            let done = total.is_some_and(|total| downloaded >= total);
            if let Some(status) = status
                .filter(|_| done || told.is_none_or(|at| now.duration_since(at) >= PROGRESS_EVERY))
            {
                told = Some(now);
                publish(&progress_app, &status);
            }
        },
        || {},
    );
    let mut transfer = std::pin::pin!(transfer);
    loop {
        match tokio::time::timeout(Duration::from_secs(5), &mut transfer).await {
            Ok(result) => return result.map_err(|e| e.to_string()),
            Err(_) => {
                let idle = last_chunk
                    .lock()
                    .map_or(started.elapsed(), |last| last.elapsed());
                if idle >= DOWNLOAD_STALL {
                    return Err(format!(
                        "The update download stopped receiving data for {} seconds.",
                        DOWNLOAD_STALL.as_secs()
                    ));
                }
            }
        }
    }
}

/// What Core's checks found: a newer release is offered, none means this
/// version is current. A download already under way or done is left as it
/// is. With automatic updates on, an offered release is fetched at once.
pub(crate) fn found(app: &AppHandle, update: AppUpdate, manual: bool) {
    let Ok(current) = snapshot(app) else {
        return;
    };
    if matches!(current.phase, "downloading" | "ready") {
        return;
    }
    let Some(release) = update.release else {
        if manual || current.phase != "idle" {
            let _ = phase(app, "current", None, None);
        }
        return;
    };
    if phase(app, "available", Some(release.version.clone()), None).is_err() {
        return;
    }
    if let Ok(mut state) = app.state::<DesktopUpdates>().state.lock() {
        state.status.prompt = update.prompt;
        publish(app, &state.status);
    }
    #[cfg(not(feature = "demo"))]
    if core_ports::core(app)
        .store
        .load_fields(&[])
        .is_ok_and(|workspace| app_core::app_updates::automatic_updates(&workspace))
    {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(error) = download(app, release.version).await {
                log::error!("[updater] automatic download failed: {error}");
            }
        });
    }
}

/// The person's check: Core asks GitHub now. Its answer reaches `found`
/// through Core's `app-update` event; only a check that joined one already
/// under way, whose answer was published before, is taken from the return.
pub(crate) async fn check(app: AppHandle) -> Result<UpdateStatus, String> {
    phase(&app, "checking", None, None)?;
    match core_ports::core(&app).check_app_update().await {
        Ok(update) => {
            if snapshot(&app)?.phase == "checking" {
                found(&app, update, true);
            }
            snapshot(&app)
        }
        Err(error) => {
            phase(&app, "error", None, Some(error.to_string()))?;
            Err(error.to_string())
        }
    }
}

#[cfg(feature = "demo")]
pub(crate) async fn download(app: AppHandle, _version: String) -> Result<UpdateStatus, String> {
    snapshot(&app)
}

/// Fetches the signed manifest for `version`, the release Core found, and
/// downloads and verifies its bundle, ready to install on exit.
#[cfg(not(feature = "demo"))]
pub(crate) async fn download(app: AppHandle, version: String) -> Result<UpdateStatus, String> {
    let updates = app.state::<DesktopUpdates>();
    if updates
        .busy
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return snapshot(&app);
    }
    let _busy = Busy(&updates.busy);
    if snapshot(&app)?.phase == "ready" {
        return snapshot(&app);
    }
    let result = async {
        let source = UpdateSource::current(&app)?;
        let public_key = public_key(&app).ok_or("This build installs no signed updates.")?;
        let mut update = app
            .updater_builder()
            .pubkey(public_key)
            .endpoints(vec![source
                .manifest
                .parse()
                .map_err(|_| "Invalid update endpoint.")?])
            .map_err(|e| e.to_string())?
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| e.to_string())?
            .check()
            .await
            .map_err(|e| e.to_string())?
            .ok_or("The signed update manifest is not available.")?;
        if update.version != version.trim_start_matches('v') {
            return Err("The signed manifest is for a different version.".into());
        }
        if !source.approves(&update.download_url) {
            return Err("The update download source is not approved.".into());
        }
        phase(&app, "downloading", Some(version.clone()), None)?;
        let bytes = download_verified(&app, &mut update).await?;
        updates
            .state
            .lock()
            .map_err(|_| "Update state is unavailable.")?
            .pending = Some((update, bytes));
        phase(&app, "ready", Some(version.clone()), None)
    }
    .await;
    match result {
        Ok(status) => Ok(status),
        Err(error) => {
            phase(&app, "error", Some(version), Some(error.clone()))?;
            Err(error)
        }
    }
}

pub(crate) fn request_install(app: &AppHandle, version: Option<&str>) -> Result<(), String> {
    let updates = app.state::<DesktopUpdates>();
    let mut state = updates
        .state
        .lock()
        .map_err(|_| "Update state is unavailable.")?;
    if state.pending.is_none()
        || version.is_some_and(|version| state.status.version.as_deref() != Some(version))
    {
        return Err("No verified update is ready.".into());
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
        .map(|w| app_core::app_updates::automatic_updates(&w))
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
        record_install(app, InstallPhase::Installing, &update.version, None);
        match update.install(bytes) {
            Ok(()) => record_install(app, InstallPhase::Installed, &update.version, None),
            Err(error) => {
                record_install(
                    app,
                    InstallPhase::Error,
                    &update.version,
                    Some(error.to_string()),
                );
                log::error!("[updater] installation failed: {error}");
            }
        }
    }
}

fn record_install(app: &AppHandle, phase: InstallPhase, version: &str, message: Option<String>) {
    let record = InstallRecord {
        phase,
        version: version.into(),
        message,
        at: app_core::clock::now().to_rfc3339(),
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
            app_core::app_updates::last_install(&record, &running).map_err(|e| e.to_string())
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
