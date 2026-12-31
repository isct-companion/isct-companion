//! The Swift bridge's reports (`SystemEvents.swift`).
use app_core::sync::Network;

unsafe extern "C" {
    fn isct_watch_system_events(
        power: extern "C" fn(bool),
        path: extern "C" fn(bool, bool),
        clock: extern "C" fn(),
    );
}

pub(super) fn watch() {
    // SAFETY: the callbacks have process lifetime and match the Swift bridge.
    unsafe { isct_watch_system_events(super::power_changed, path_changed, super::clock_changed) }
}

extern "C" fn path_changed(online: bool, expensive: bool) {
    super::network_changed(match (online, expensive) {
        (false, _) => Network::Offline,
        (true, true) => Network::Cellular,
        (true, false) => Network::Wifi,
    });
}
