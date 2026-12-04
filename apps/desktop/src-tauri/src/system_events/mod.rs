//! The system's own events the desktop passes on: sleep and wake, and the
//! network path changing. Each platform's file turns its OS notifications
//! into these calls; nothing here polls (`approach/core-deadline-plan`).
use crate::core_ports;
use app_core::plan::{Hint, Network};
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(target_os = "macos")]
pub(crate) use macos::online;
#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
use windows as platform;

/// Starts listening, once, for the life of the app.
pub(crate) fn start(app: &AppHandle) {
    platform::watch(app.clone());
}

/// The system is going to sleep: Core holds its work.
fn sleeping(app: &AppHandle) {
    core_ports::core(app).sync_hint(Hint::Suspend);
}

/// The system woke: Core runs what came due while it slept, and the
/// deadline timer, whose sleep stood still meanwhile, sets itself again.
fn woke(app: &AppHandle) {
    core_ports::core(app).sync_hint(Hint::Resume);
    app.state::<core_ports::DesktopRuntime>().rearm();
}

/// The network path changed: Core hears the new kind when the kind changed,
/// and otherwise that the way changed within it (home Wi-Fi to campus
/// Wi-Fi), so a paused school host is probed again. The campus VPN looks
/// again at the tunnel and at whether it is on campus.
fn network_changed(app: &AppHandle, network: Network) {
    static LAST: Mutex<Option<Network>> = Mutex::new(None);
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
