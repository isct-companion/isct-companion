//! What the system reports to Core: sleep, the network and the clock.
use crate::core_ports;
use app_core::sync::{Hint, Network};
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

/// The system clock was set or synced. The timer sleeps on the monotonic
/// clock, so it reads the wall-clock deadline again, as after a wake.
extern "C" fn clock_changed() {
    let Some(app) = APP.get() else { return };
    app.state::<core_ports::DesktopRuntime>().rearm();
}

/// Whether the system reports a route to the internet.
pub(crate) fn online() -> bool {
    LAST.lock()
        .is_ok_and(|last| matches!(*last, Some(Network::Wifi | Network::Cellular)))
}

/// Switching between two Wi-Fi networks can unblock a host even when the network kind stays the same.
fn network_changed(network: Network) {
    let kind_changed = LAST
        .lock()
        .map(|mut last| last.replace(network) != Some(network))
        .unwrap_or(true);
    let hint = if kind_changed {
        Hint::Network { network }
    } else {
        Hint::NetworkPath
    };
    report_path(hint);
}

fn report_path(hint: Hint) {
    let Some(app) = APP.get() else { return };
    core_ports::core(app).sync_hint(hint);
    #[cfg(tool = "campus-vpn")]
    crate::plugins::campus_vpn::network_changed(app);
}
