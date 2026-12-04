//! The campus VPN tool, as the `campus-vpn` plugin
//! (`plugin:campus-vpn|status`, `connect`, `disconnect`, `on_demand`,
//! `install`): install once, then one press signs in to the APM with the
//! saved Tokyo Tech account and connects, or on-demand connecting signs in
//! when something uses the campus network. The helper ends any tunnel left
//! unused, by limits Core gives it. Decisions are app-core's; this plugin
//! carries them to the webview and the helper and does the IO (`helper`).
use crate::{core_ports::core, require_local_main, CommandError};
use app_core::vpn::{VpnError, VpnService, VpnState};
use serde::Serialize;
use std::sync::Arc;
use tauri::Manager;

mod helper;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

/// The system's network path changed (`system_events`): Core rereads
/// whether the device is on campus.
pub(crate) fn network_changed(app: &tauri::AppHandle) {
    // The system's first network report may come before the plugin is set up.
    let Some(service) = app
        .try_state::<Arc<VpnService>>()
        .map(|state| state.inner().clone())
    else {
        return;
    };
    // Standby may look names up.
    tauri::async_runtime::spawn_blocking(move || service.network(addresses()));
}

pub(crate) fn init() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri::plugin::Builder::new("campus-vpn")
        .invoke_handler(tauri::generate_handler![
            status, connect, disconnect, on_demand, publishers, install
        ])
        .setup(|app, _| {
            app.manage(helper::service(own_helper(app)));
            super::grant_main(app, "campus-vpn")?;
            Ok(())
        })
        // After the app's setup: the watch reads Core's sessions and emits to
        // the main window, both of which exist by then.
        .on_event(|app, event| {
            if let tauri::RunEvent::Ready = event {
                let service = service(app);
                helper::start(app, service.clone());
                // This device's choice, kept across launches.
                let stored = core(app)
                    .store
                    .device_preference("/campusVpnOnDemand")
                    .unwrap_or_else(|error| {
                        log::warn!("[vpn] on-demand preference is unreadable: {error}");
                        None
                    });
                let publishers = core(app)
                    .store
                    .device_preference("/campusVpnPublishers")
                    .ok()
                    .flatten()
                    .and_then(|value| serde_json::from_value::<Vec<String>>(value).ok());
                let on_demand = stored.and_then(|value| value.as_bool()) == Some(true);
                tauri::async_runtime::spawn_blocking(move || {
                    service.network(addresses());
                    service.set_publishers(publishers);
                    service.set_on_demand(on_demand);
                });
            }
        })
        .build()
}

/// What the webview renders: a stable state name plus, for failures, the
/// error code the UI keys its guidance on.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct VpnStatus {
    state: &'static str,
    address: Option<String>,
    /// When the APM session ends (RFC 3339), for the countdown.
    expires_at: Option<String>,
    /// Whether on-demand connecting is on now; it turns itself off on what
    /// retrying cannot fix.
    on_demand: bool,
    /// While on-demand has spent the hour's sign-ins, when it resumes
    /// (RFC 3339).
    demand_paused_until: Option<String>,
    /// On the campus network, where the VPN is not needed.
    on_campus: bool,
    /// The publisher sites sent through the tunnel, and whether that is the
    /// default list.
    publishers: Vec<String>,
    publishers_default: bool,
    error: Option<&'static str>,
    detail: Option<String>,
}

impl From<VpnState> for VpnStatus {
    fn from(state: VpnState) -> Self {
        let blank = |state| Self {
            state,
            address: None,
            expires_at: None,
            on_demand: false,
            demand_paused_until: None,
            on_campus: false,
            publishers: Vec::new(),
            publishers_default: true,
            error: None,
            detail: None,
        };
        match state {
            VpnState::Disconnected => blank("disconnected"),
            VpnState::Connecting => blank("connecting"),
            VpnState::Connected {
                address,
                expires_at,
            } => Self {
                address,
                expires_at: expires_at.map(|at| at.to_rfc3339()),
                ..blank("connected")
            },
            VpnState::Error(error) => Self {
                error: Some(error.code()),
                detail: Some(error.to_string()),
                ..blank("error")
            },
        }
    }
}

/// This device's addresses, for Core to tell the campus network apart.
fn addresses() -> Vec<std::net::IpAddr> {
    if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .map(|entry| entry.ip())
        .collect()
}

/// The webview's status: `state` with whether on-demand connecting is on.
fn report(service: &VpnService, state: VpnState) -> VpnStatus {
    VpnStatus {
        on_demand: service.on_demand(),
        on_campus: service.on_campus(),
        publishers: service.publishers(),
        publishers_default: service.publishers_are_default(),
        demand_paused_until: service
            .demand_paused_until(app_core::clock::now())
            .map(|at| at.to_rfc3339()),
        ..state.into()
    }
}

fn service(app: &tauri::AppHandle) -> Arc<VpnService> {
    app.state::<Arc<VpnService>>().inner().clone()
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, CommandError> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| CommandError::from(error.to_string()))
}

#[tauri::command]
async fn status(webview: tauri::Webview, app: tauri::AppHandle) -> Result<VpnStatus, CommandError> {
    require_local_main(&webview)?;
    let status = settled(service(&app), VpnService::refresh).await?;
    // A development build without a staged payload can still use an installed helper.
    if status.error == Some("helper_not_installed") && !payload(&app)?.exists() {
        return Ok(VpnStatus {
            state: "unavailable",
            error: None,
            detail: None,
            ..status
        });
    }
    Ok(status)
}

/// The helper launchd runs for this app: the bundled one, in place, links
/// resolved as the helper reports its own file. On Windows the installer
/// copies the helper elsewhere, so there is none to compare.
#[cfg(target_os = "macos")]
fn own_helper(app: &tauri::AppHandle) -> Option<std::path::PathBuf> {
    let bundled = payload(app).ok()?;
    Some(std::fs::canonicalize(&bundled).unwrap_or(bundled))
}

#[cfg(target_os = "windows")]
fn own_helper(_app: &tauri::AppHandle) -> Option<std::path::PathBuf> {
    None
}

/// The bundled helper. `tauri.mjs` bundles `resources/vpn/` under its own path.
fn payload(app: &tauri::AppHandle) -> Result<std::path::PathBuf, CommandError> {
    Ok(app
        .path()
        .resource_dir()
        .map_err(|error| CommandError::from(error.to_string()))?
        .join("resources/vpn")
        .join(helper::HELPER))
}

/// Runs `work` off the main thread and reports where it left the service.
async fn settled(
    service: Arc<VpnService>,
    work: fn(&VpnService) -> VpnState,
) -> Result<VpnStatus, CommandError> {
    let running = service.clone();
    let state = blocking(move || work(&running)).await?;
    Ok(report(&service, state))
}

/// Signs in to the APM and connects, when Core says a press may spend a
/// one-time login.
#[tauri::command]
async fn connect(
    webview: tauri::Webview,
    app: tauri::AppHandle,
) -> Result<VpnStatus, CommandError> {
    require_local_main(&webview)?;
    let service = service(&app);
    let pressing = service.clone();
    let login = match blocking(move || pressing.press()).await? {
        Ok(login) => login,
        Err(state) => return Ok(report(&service, state)),
    };
    let session = core(&app)
        .sessions()
        .campus_vpn_login()
        .await
        .map(|login| login.cookie);
    let connecting = service.clone();
    let state = blocking(move || connecting.signed_in(login, session)).await?;
    Ok(report(&service, state))
}

/// Turns on-demand connecting on or off for now; the page keeps the choice
/// in this device's preferences, which the next launch reads.
#[tauri::command]
async fn on_demand(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    enabled: bool,
) -> Result<VpnStatus, CommandError> {
    require_local_main(&webview)?;
    let service = service(&app);
    let setting = service.clone();
    blocking(move || setting.set_on_demand(enabled)).await?;
    Ok(report(&service, service.state()))
}

/// The publisher list as the person edited it, or `None` for the default;
/// the page stores the choice.
#[tauri::command]
async fn publishers(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    list: Option<Vec<String>>,
) -> Result<VpnStatus, CommandError> {
    require_local_main(&webview)?;
    let service = service(&app);
    let setting = service.clone();
    blocking(move || setting.set_publishers(list)).await?;
    Ok(report(&service, service.state()))
}

#[tauri::command]
async fn disconnect(
    webview: tauri::Webview,
    app: tauri::AppHandle,
) -> Result<VpnStatus, CommandError> {
    require_local_main(&webview)?;
    settled(service(&app), VpnService::disconnect).await
}

/// Installs or updates the helper: the system's own prompt on Windows (UAC),
/// and on macOS a daemon inside the app that the person allows once in
/// System Settings. A declined prompt returns the unchanged status.
#[tauri::command]
async fn install(
    webview: tauri::Webview,
    app: tauri::AppHandle,
) -> Result<VpnStatus, CommandError> {
    require_local_main(&webview)?;
    let helper = payload(&app)?;
    if !helper.exists() {
        return Err("this build does not include the campus VPN helper".into());
    }
    let resources = helper
        .parent()
        .ok_or("this build does not include the campus VPN helper")?
        .to_path_buf();
    let outcome = blocking(move || helper::run_install(&resources))
        .await?
        .map_err(CommandError::from)?;
    let service = service(&app);
    match outcome {
        #[cfg(target_os = "windows")]
        helper::Install::Declined => return settled(service, VpnService::refresh).await,
        // An earlier helper may still answer until the new one is allowed.
        #[cfg(target_os = "macos")]
        helper::Install::NeedsApproval => {
            let state = service.failed(VpnError::HelperNeedsApproval);
            return Ok(report(&service, state));
        }
        #[cfg(target_os = "macos")]
        helper::Install::Stuck => {
            let state = service.failed(VpnError::HelperRegistrationStuck);
            return Ok(report(&service, state));
        }
        helper::Install::Ready => {}
    }
    // launchd and the service manager start the helper asynchronously, and
    // an updated one replaces the running one once its link closes; give it
    // a moment to listen. A helper still missing after that is reported as
    // such (macOS: `HelperNotStarting`), never as installed.
    for _ in 0..30 {
        let reading = service.clone();
        let state = blocking(move || reading.refresh()).await?;
        if !matches!(&state, VpnState::Error(error) if error.install_fixes()) {
            return Ok(report(&service, state));
        }
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    }
    settled(service, VpnService::refresh).await
}
