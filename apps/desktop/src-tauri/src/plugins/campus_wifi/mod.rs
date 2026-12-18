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
//! Core runs the sign-in (`campus_wifi::connect`) over a client bound to the
//! Wi-Fi (`campus_wifi::bound`). The system half (`system`) finds the
//! interface, joins ScienceTokyo, reports address changes and reads the
//! lease's DNS server.
use crate::CommandError;

use app_core::{
    campus_wifi::{
        self, bound, CampusWifiOutcome, Joined, Network, Step as CampusWifiStep, WifiError,
        WifiPorts,
    },
    error_code::ErrorCode,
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

pub(crate) fn init() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri::plugin::Builder::new("campus-wifi")
        .invoke_handler(tauri::generate_handler![status, connect])
        .setup(|app, _| {
            super::grant_main(app, "campus-wifi")?;
            Ok(())
        })
        .build()
}

#[tauri::command]
async fn status(webview: tauri::Webview) -> Result<CampusWifiStatus, CommandError> {
    crate::require_local_main(&webview)?;
    let status = read_status().await?;
    log::info!("[campus-wifi] status {status:?}");
    Ok(status)
}

async fn read_status() -> Result<CampusWifiStatus, WifiError> {
    let wifi = Wifi::find()?;
    let address = match wifi.network() {
        Network::Portal(address) => address,
        Network::ScienceTokyoX => return Ok(CampusWifiStatus::ScienceTokyoX),
        Network::Other => return Ok(CampusWifiStatus::Other),
    };
    Ok(if campus_wifi::online(&wifi.http(address)?).await? {
        CampusWifiStatus::SignedIn
    } else {
        CampusWifiStatus::SignInRequired
    })
}

/// One sign-in, run by Core. Leaving ScienceTokyoX needs
/// `leave_science_tokyo_x`, so the user can confirm it first.
#[tauri::command]
async fn connect(
    webview: tauri::Webview,
    app: AppHandle,
    leave_science_tokyo_x: bool,
    on_step: tauri::ipc::Channel<CampusWifiStep>,
) -> Result<CampusWifiOutcome, CommandError> {
    crate::require_local_main(&webview)?;
    let auth = app.state::<Arc<SchoolAuthService>>().inner().clone();
    let wifi = Wifi::find()?;
    let step = |step| {
        let _ = on_step.send(step);
    };
    let runtime = app.state::<crate::core_ports::DesktopRuntime>();
    let outcome = tokio::select! {
        result = campus_wifi::connect(&wifi, auth, leave_science_tokyo_x, step) => result?,
        () = runtime.closed() => {
            return Err(CommandError::new(ErrorCode::Stopped, "the app is closing"))
        }
    };
    log::info!("[campus-wifi] {outcome:?}");
    Ok(outcome)
}

/// This computer's Wi-Fi interface, as Core's ports.
struct Wifi {
    interface: String,
}

impl Wifi {
    fn find() -> Result<Self, WifiError> {
        Ok(Self {
            interface: system::interface().ok_or(WifiError::NoInterface)?,
        })
    }
}

impl WifiPorts for Wifi {
    type Http = reqwest::Client;

    fn network(&self) -> Network {
        bound::network(&self.interface)
    }

    async fn join(&self) -> Result<Joined, WifiError> {
        let name = self.interface.clone();
        tauri::async_runtime::spawn_blocking(move || system::join(&name))
            .await
            .map_err(|error| WifiError::System(error.to_string()))??;
        wait_for_address(&self.interface).await.map(Joined::Address)
    }

    fn http(&self, address: Ipv4Addr) -> Result<reqwest::Client, WifiError> {
        bound::client(&self.interface, address, system::lease_dns(&self.interface))
    }
}

/// The ScienceTokyo address the interface leases after a join. The default path
/// can stay on Ethernet meanwhile, so the interface's own addresses are watched.
async fn wait_for_address(interface: &str) -> Result<Ipv4Addr, WifiError> {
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
        .map_err(|_| WifiError::NoAddress)?
}
