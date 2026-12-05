//! The system's own events the desktop passes on: sleep and wake, and the
//! network path changing. Each platform's file turns its OS notifications
//! into these calls; nothing here polls (`approach/core-deadline-plan`).
use crate::core_ports;
use app_core::plan::{Hint, Network};
use std::sync::{Mutex, OnceLock};
use tauri::{AppHandle, Manager};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
use windows as platform;

static APP: OnceLock<AppHandle> = OnceLock::new();
static LAST: Mutex<Option<Network>> = Mutex::new(None);

pub(crate) fn start(app: &AppHandle) {
    if APP.set(app.clone()).is_ok() {
        platform::watch();
    }
}

extern "C" fn power_changed(asleep: bool) {
    let Some(app) = APP.get() else { return };
    if asleep {
        core_ports::core(app).sync_hint(Hint::Suspend);
    } else {
        core_ports::core(app).sync_hint(Hint::Resume);
        app.state::<core_ports::DesktopRuntime>().rearm();
    }
}

// The macOS school web view also uses the last path to classify load failures.
#[cfg(target_os = "macos")]
pub(crate) fn online() -> bool {
    LAST.lock()
        .is_ok_and(|last| matches!(*last, Some(Network::Wifi | Network::Cellular)))
}

/// The network path changed: Core hears the new kind when the kind changed,
/// and otherwise that the way changed within it (home Wi-Fi to campus
/// Wi-Fi), so a paused school host is probed again. The campus VPN looks
/// again at the tunnel and at whether it is on campus.
fn network_changed(network: Network) {
    let Some(app) = APP.get() else { return };
    let kind_changed = LAST
        .lock()
        .map(|mut last| last.replace(network) != Some(network))
        .unwrap_or(true);
    let hint = if kind_changed {
        Hint::Network { network }
    } else {
        Hint::NetworkPath
    };
    core_ports::core(app).sync_hint(hint);
    #[cfg(tool = "campus-vpn")]
    crate::plugins::campus_vpn::network_changed(app);
}
