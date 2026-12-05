//! ScienceTokyo campus Wi-Fi sign-in, as the `campus-wifi` plugin
//! (`plugin:campus-wifi|status`, `connect`). `build.rs` builds it for macOS
//! only.
//!
//! `ScienceTokyo` is WPA2-PSK with a passphrase the NOC publishes, followed by
//! a Cisco Meraki sign-on splash that lasts 12 hours. Science and engineering
//! members sign in with their 理工学系 Portal ID and password, the app's
//! `TokyoTech` profile. Sign-in runs only when the user asks; a failure is
//! reported and not retried.
//!
//! Until the splash is passed, macOS keeps Wi-Fi out of the default route and
//! system DNS, so requests are bound to the Wi-Fi interface and names are
//! resolved by hickory against the lease's DNS server, from the Wi-Fi address.
use crate::{coded, shell, CommandError};

use app_core::{
    campus_wifi::{
        self, apple, Network, Outcome as CampusWifiOutcome, Step as CampusWifiStep, SSID,
    },
    school_auth::SchoolAuthService,
};
use objc2_core_wlan::CWWiFiClient;
use serde::Serialize;
use std::{
    net::Ipv4Addr,
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager};

/// Published on https://www.noc.cii.isct.ac.jp/wireless/st-guide/, as is the
/// client range below.
const PASSPHRASE: &str = "STWireless";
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
    let interface = wifi_interface().ok_or("No Wi-Fi interface found.")?;
    let address = match apple::network(&interface) {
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
    let _busy = state
        .0
        .try_lock()
        .map_err(|_| "A Wi-Fi sign-in is already running.".to_string())?;
    let step = |step| {
        let _ = on_step.send(step);
    };
    let result = sign_in(&app, leave_science_tokyo_x, step).await;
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
    let interface = wifi_interface().ok_or("No Wi-Fi interface found.")?;
    let address = match apple::network(&interface) {
        Network::Portal(address) => address,
        Network::ScienceTokyoX if !leave_science_tokyo_x => {
            return Ok(CampusWifiOutcome::ScienceTokyoX)
        }
        _ => {
            step(CampusWifiStep::Joining);
            let name = interface.clone();
            tauri::async_runtime::spawn_blocking(move || join(&name))
                .await
                .map_err(shell)??;
            let started = Instant::now();
            loop {
                if let Network::Portal(address) = apple::network(&interface) {
                    break address;
                }
                if started.elapsed() > Duration::from_secs(30) {
                    return Err(format!("{SSID} did not assign an address.").into());
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        }
    };
    campus_wifi::sign_in(&client(&interface, address)?, &credentials, step)
        .await
        .map_err(coded)
}

/// BSD name of the Wi-Fi interface, e.g. `en0`.
fn wifi_interface() -> Option<String> {
    // SAFETY: CoreWLAN getters without side effects; reading the interface
    // name needs no location permission (only SSID/BSSID do).
    unsafe {
        CWWiFiClient::sharedWiFiClient()
            .interface()?
            .interfaceName()
            .map(|name| name.to_string())
    }
}

fn join(interface: &str) -> Result<(), CommandError> {
    let output = Command::new("/usr/sbin/networksetup")
        .args(["-setairportnetwork", interface, SSID, PASSPHRASE])
        .output()
        .map_err(|error| format!("Could not run networksetup: {error}"))?;
    // networksetup reports most failures on stdout with exit status 0.
    let message = String::from_utf8_lossy(&output.stdout).trim().to_string();
    match (output.status.success(), message.is_empty()) {
        (true, true) => Ok(()),
        (_, false) => Err(message.into()),
        (false, true) => Err(format!("Could not join {SSID}.").into()),
    }
}

/// HTTP over the Wi-Fi interface with a cookie store (the splash keeps its
/// session in cookies) and a resolver bound to the Wi-Fi address.
fn client(interface: &str, address: Ipv4Addr) -> Result<reqwest::Client, CommandError> {
    // The lease's DNS server, then a public one (the campus allows public DNS
    // before sign-in).
    let lease = Command::new("/usr/sbin/ipconfig")
        .args(["getoption", interface, "domain_name_server"])
        .output()
        .ok()
        .and_then(|output| String::from_utf8_lossy(&output.stdout).trim().parse().ok());
    apple::client(interface, address, lease).map_err(coded)
}
