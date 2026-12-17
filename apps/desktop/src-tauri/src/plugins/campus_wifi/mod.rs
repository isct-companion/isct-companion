//! ScienceTokyo campus Wi-Fi sign-in, as the `campus-wifi` plugin
//! (`plugin:campus-wifi|status`, `connect`). `build.rs` names the systems it
//! is built for.
//!
//! `ScienceTokyo` is WPA2-PSK with a passphrase the NOC publishes, followed by
//! a Cisco Meraki sign-on splash that lasts 12 hours. Science and engineering
//! members sign in with their 理工学系 Portal ID and password, the app's
//! `TokyoTech` profile. Sign-in runs only when the user asks; a failure is
//! reported and not retried.
//!
//! Core signs in over a client bound to the Wi-Fi (`campus_wifi::bound`). The
//! system half (`system`) finds the interface, joins ScienceTokyo, reports
//! address changes and reads the lease's DNS server.
use crate::{coded, shell, CommandError};

use app_core::{
    campus_wifi::{
        self, bound, Network, Outcome as CampusWifiOutcome, Step as CampusWifiStep, WifiError,
    },
    school_auth::SchoolAuthService,
};
use serde::Serialize;
use std::{net::Ipv4Addr, sync::Arc, time::Duration};
use tauri::{AppHandle, Manager};

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod system;
#[cfg(target_os = "windows")]
#[path = "windows.rs"]
mod system;

/// What the Wi-Fi interface is on right now, checked when the page opens.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum CampusWifiStatus {
    /// ScienceTokyo with the splash already passed.
    SignedIn,
    /// ScienceTokyo, still behind the splash.
    SignInRequired,
    ScienceTokyoX,
    Other,
}

/// Serialises clicks: one sign-in at a time.
#[derive(Default)]
struct CampusWifi(tokio::sync::Mutex<()>);

pub(crate) fn init() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri::plugin::Builder::new("campus-wifi")
        .invoke_handler(tauri::generate_handler![status, connect])
        .setup(|app, _| {
            app.manage(CampusWifi::default());
            super::grant_main(app, "campus-wifi")?;
            Ok(())
        })
        .build()
}

#[tauri::command]
async fn status(webview: tauri::Webview) -> Result<CampusWifiStatus, CommandError> {
    crate::require_local_main(&webview)?;
    let result = read_status().await;
    log::info!("[campus-wifi] status {result:?}");
    result
}

async fn read_status() -> Result<CampusWifiStatus, CommandError> {
    let interface = system::interface().ok_or("tools.campusWifi.noInterface")?;
    let address = match bound::network(&interface) {
        Network::Portal(address) => address,
        Network::ScienceTokyoX => return Ok(CampusWifiStatus::ScienceTokyoX),
        Network::Other => return Ok(CampusWifiStatus::Other),
    };
    Ok(
        if campus_wifi::online(&client(&interface, address)?)
            .await
            .map_err(coded)?
        {
            CampusWifiStatus::SignedIn
        } else {
            CampusWifiStatus::SignInRequired
        },
    )
}

/// Joins ScienceTokyo if needed, then signs in once. Leaving ScienceTokyoX
/// needs `leave_science_tokyo_x`, so the user can confirm it first.
#[tauri::command]
async fn connect(
    webview: tauri::Webview,
    app: AppHandle,
    state: tauri::State<'_, CampusWifi>,
    leave_science_tokyo_x: bool,
    on_step: tauri::ipc::Channel<CampusWifiStep>,
) -> Result<CampusWifiOutcome, CommandError> {
    crate::require_local_main(&webview)?;
    let _busy = state.0.try_lock().map_err(|_| "error.busy")?;
    let step = |step| {
        let _ = on_step.send(step);
    };
    let runtime = app.state::<crate::core_ports::DesktopRuntime>();
    let result = tokio::select! {
        result = sign_in(&app, leave_science_tokyo_x, step) => result,
        () = runtime.closed() => Err("error.stopped".into()),
    };
    log::info!("[campus-wifi] {result:?}");
    result
}

async fn sign_in(
    app: &AppHandle,
    leave_science_tokyo_x: bool,
    step: impl Fn(CampusWifiStep),
) -> Result<CampusWifiOutcome, CommandError> {
    let auth = app.state::<Arc<SchoolAuthService>>().inner().clone();
    let Some(credentials) = campus_wifi::saved_account(auth).await.map_err(coded)? else {
        return Ok(CampusWifiOutcome::NeedsAccount);
    };
    let interface = system::interface().ok_or("tools.campusWifi.noInterface")?;
    let address = match bound::network(&interface) {
        Network::Portal(address) => address,
        Network::ScienceTokyoX if !leave_science_tokyo_x => {
            return Ok(CampusWifiOutcome::ScienceTokyoX)
        }
        _ => {
            step(CampusWifiStep::Joining);
            let name = interface.clone();
            tauri::async_runtime::spawn_blocking(move || system::join(&name))
                .await
                .map_err(shell)?
                .map_err(|error| {
                    log::warn!("[campus-wifi] join failed: {error}");
                    "tools.campusWifi.joinFailed"
                })?;
            wait_for_address(&interface).await?
        }
    };
    campus_wifi::sign_in(&client(&interface, address)?, &credentials, step)
        .await
        .map_err(coded)
}

/// The ScienceTokyo address the interface leases after a join. The default path
/// can stay on Ethernet meanwhile, so the interface's own addresses are watched.
async fn wait_for_address(interface: &str) -> Result<Ipv4Addr, CommandError> {
    // Subscribe before the first check: DHCP can complete during the join.
    let mut changes = system::AddressChanges::new()?;
    let address = async {
        loop {
            if let Network::Portal(address) = bound::network(interface) {
                return Ok(address);
            }
            changes.next().await?;
        }
    };
    tokio::time::timeout(Duration::from_secs(30), address)
        .await
        .map_err(|_| coded(WifiError::NoAddress))?
}

fn client(interface: &str, address: Ipv4Addr) -> Result<reqwest::Client, CommandError> {
    bound::client(interface, address, system::lease_dns(interface)).map_err(coded)
}
