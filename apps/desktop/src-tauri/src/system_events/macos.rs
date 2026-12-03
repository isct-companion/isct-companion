//! macOS: NSWorkspace's sleep and wake notifications, and Network.framework's
//! path monitor, which also tells "offline" from "no route to this host" for
//! school pages (`school_webkit::failure`). objc2 has no Network.framework
//! binding, so its C calls are declared here.
use app_core::plan::Network;
use block2::RcBlock;
use objc2_app_kit::{
    NSWorkspace, NSWorkspaceDidWakeNotification, NSWorkspaceWillSleepNotification,
};
use objc2_foundation::{NSNotification, NSNotificationName};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::AppHandle;

static SATISFIED: AtomicBool = AtomicBool::new(false);

#[link(name = "Network", kind = "framework")]
unsafe extern "C" {
    fn nw_path_monitor_create() -> *mut c_void;
    fn nw_path_monitor_set_queue(monitor: *mut c_void, queue: *mut c_void);
    fn nw_path_monitor_set_update_handler(
        monitor: *mut c_void,
        handler: &block2::DynBlock<dyn Fn(*mut c_void)>,
    );
    fn nw_path_monitor_start(monitor: *mut c_void);
    fn nw_path_get_status(path: *mut c_void) -> i32;
    fn nw_path_is_expensive(path: *mut c_void) -> bool;
}
unsafe extern "C" {
    fn dispatch_get_global_queue(identifier: isize, flags: usize) -> *mut c_void;
}

/// `nw_path_status_satisfied`.
const SATISFIED_STATUS: i32 = 1;
/// `QOS_CLASS_UTILITY`.
const UTILITY: isize = 0x11;

pub(super) fn watch(app: AppHandle) {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        watch_power(&app);
        watch_path(app);
    });
}

/// Sleep and wake arrive on the main thread, from the workspace's own center.
fn watch_power(app: &AppHandle) {
    let center = NSWorkspace::sharedWorkspace().notificationCenter();
    let observe = |name: &NSNotificationName, run: fn(&AppHandle)| {
        let app = app.clone();
        let block = RcBlock::new(move |_: NonNull<NSNotification>| run(&app));
        // SAFETY: no object filter and no queue: the block runs on the
        // posting thread. The center keeps the block for the life of the app.
        let observer = unsafe {
            center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
        };
        std::mem::forget(observer);
    };
    // SAFETY: AppKit's constant notification names.
    unsafe {
        observe(NSWorkspaceWillSleepNotification, super::sleeping);
        observe(NSWorkspaceDidWakeNotification, super::woke);
    }
}

/// The path monitor reports at start and on every change of the path,
/// including a tunnel's interface coming or going. Until its first update the
/// path counts as unsatisfied, which keeps WebKit's own reading.
fn watch_path(app: AppHandle) {
    let handler = RcBlock::new(move |path: *mut c_void| {
        // SAFETY: Network.framework passes a live `nw_path_t`.
        let (status, expensive) = unsafe { (nw_path_get_status(path), nw_path_is_expensive(path)) };
        let satisfied = status == SATISFIED_STATUS;
        SATISFIED.store(satisfied, Ordering::Relaxed);
        let network = match (satisfied, expensive) {
            (false, _) => Network::Offline,
            // A hotspot or a phone's tether: metered like cellular.
            (true, true) => Network::Cellular,
            (true, false) => Network::Wifi,
        };
        super::network_changed(&app, network);
    });
    // SAFETY: plain Network.framework and libdispatch calls; the monitor
    // copies the handler and is never released.
    unsafe {
        let monitor = nw_path_monitor_create();
        if monitor.is_null() {
            log::error!("[network] the path monitor could not be created");
            return;
        }
        nw_path_monitor_set_queue(monitor, dispatch_get_global_queue(UTILITY, 0));
        nw_path_monitor_set_update_handler(monitor, &handler);
        nw_path_monitor_start(monitor);
    }
}

pub(crate) fn online() -> bool {
    SATISFIED.load(Ordering::Relaxed)
}
