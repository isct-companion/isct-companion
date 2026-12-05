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
use std::time::{Duration, Instant};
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
    download: tokio::sync::Mutex<()>,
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
impl UpdateStatus {
    fn set_phase(&mut self, phase: &'static str, version: Option<String>, message: Option<String>) {
        self.phase = phase;
        self.version = version;
        self.message = message;
        self.progress = None;
        if phase == "error" {
            self.prompt = false;
        }
    }
}

/// Publish the completed transition in the same order as the native state changes.
fn change(app: &AppHandle, apply: impl FnOnce(&mut UpdateStatus) -> bool) -> Result<bool, String> {
    let updates = app.state::<DesktopUpdates>();
    let mut state = updates
        .state
        .lock()
        .map_err(|_| "Update state is unavailable.")?;
    if !apply(&mut state.status) {
        return Ok(false);
    }
    state.status.signed_updates = public_key(app).is_some();
    publish(app, &state.status);
    Ok(true)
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
        .map_err(|e| e.to_string())
}

/// What Core's checks found: a newer release is offered, none means this
/// version is current. A download already under way or done is left as it
/// is. With automatic updates on, an offered release is fetched at once.
pub(crate) fn found(app: &AppHandle, update: AppUpdate) {
    let release = update.release;
    let changed = change(app, |status| {
        if matches!(status.phase, "downloading" | "ready") {
            return false;
        }
        if let Some(release) = &release {
            status.set_phase("available", Some(release.version.clone()), None);
        } else {
            status.set_phase(
                if update.up_to_date { "current" } else { "idle" },
                None,
                None,
            );
        }
        status.prompt = update.prompt;
        true
    });
    if changed != Ok(true) {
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

/// The check command acknowledges completion; Core's event carries the release.
pub(crate) async fn check(app: AppHandle) -> Result<(), String> {
    if let Err(error) = core_ports::core(&app).check_app_update().await {
        change(&app, |status| {
            if matches!(status.phase, "downloading" | "ready") {
                return false;
            }
            status.set_phase("error", None, Some(error.to_string()));
            true
        })?;
    }
    Ok(())
}

#[cfg(feature = "demo")]
pub(crate) async fn download(_app: AppHandle, _version: String) -> Result<bool, String> {
    Ok(false)
}

/// Fetches the signed manifest for `version`, the release Core found, and
/// downloads and verifies its bundle, ready to install on exit.
#[cfg(not(feature = "demo"))]
pub(crate) async fn download(app: AppHandle, version: String) -> Result<bool, String> {
    let updates = app.state::<DesktopUpdates>();
    let claim = updates.download.try_lock();
    let current = snapshot(&app)?;
    if current.phase == "ready" {
        return Ok(current.version.as_ref() == Some(&version));
    }
    let Ok(_download) = claim else {
        return Ok(false);
    };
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
            .configure_client(|client| {
                client
                    .connect_timeout(DOWNLOAD_STALL)
                    .read_timeout(DOWNLOAD_STALL)
            })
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
        change(&app, |status| {
            status.set_phase("downloading", Some(version.clone()), None);
            true
        })?;
        let bytes = download_verified(&app, &mut update).await?;
        updates
            .state
            .lock()
            .map_err(|_| "Update state is unavailable.")?
            .pending = Some((update, bytes));
        change(&app, |status| {
            status.set_phase("ready", Some(version.clone()), None);
            true
        })
    }
    .await;
    match result {
        Ok(status) => Ok(status),
        Err(error) => {
            change(&app, |status| {
                status.set_phase("error", Some(version), Some(error.clone()));
                true
            })?;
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
