//! Windows: power-management's suspend and resume callbacks, and IP Helper's
//! interface changes (an adapter or a tunnel's interface coming, going or
//! changing), each read with the system's connectivity hint.
use app_core::plan::Network;
use std::ffi::c_void;
use std::sync::OnceLock;
use tauri::AppHandle;
use windows::Win32::Foundation::{HANDLE, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    GetNetworkConnectivityHint, NotifyIpInterfaceChange, MIB_IPINTERFACE_ROW, MIB_NOTIFICATION_TYPE,
};
use windows::Win32::Networking::WinSock::{
    NetworkConnectivityCostHintUnrestricted, NetworkConnectivityLevelHintConstrainedInternetAccess,
    NetworkConnectivityLevelHintInternetAccess, AF_UNSPEC, NL_NETWORK_CONNECTIVITY_HINT,
};
use windows::Win32::System::Power::{
    PowerRegisterSuspendResumeNotification, DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DEVICE_NOTIFY_CALLBACK, PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND,
};

/// The app the callbacks report to; the registrations last as long as it.
static APP: OnceLock<AppHandle> = OnceLock::new();

pub(super) fn watch(app: AppHandle) {
    if APP.set(app).is_err() {
        return;
    }
    // Both registrations live for the life of the process and are never
    // released, so their parameters and handles may leak.
    let parameters = Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
        Callback: Some(power),
        Context: std::ptr::null_mut(),
    }));
    let mut registration: *mut c_void = std::ptr::null_mut();
    // SAFETY: the parameters are leaked and so outlive the registration.
    let power = unsafe {
        PowerRegisterSuspendResumeNotification(
            DEVICE_NOTIFY_CALLBACK,
            HANDLE(std::ptr::from_mut(parameters).cast()),
            &mut registration,
        )
    };
    if power != NO_ERROR {
        log::error!("[power] suspend and resume are not reported: {power:?}");
    }
    let mut handle = HANDLE::default();
    // SAFETY: a plain callback with no context; the initial notification
    // reports the network once at start.
    let network =
        unsafe { NotifyIpInterfaceChange(AF_UNSPEC, Some(interfaces), None, true, &mut handle) };
    if network != NO_ERROR {
        log::error!("[network] interface changes are not reported: {network:?}");
    }
}

unsafe extern "system" fn power(
    _context: *const c_void,
    kind: u32,
    _setting: *const c_void,
) -> u32 {
    if let Some(app) = APP.get() {
        match kind {
            PBT_APMSUSPEND => super::sleeping(app),
            // Sent on every resume, whether or not a person is present.
            PBT_APMRESUMEAUTOMATIC => super::woke(app),
            _ => {}
        }
    }
    NO_ERROR.0
}

unsafe extern "system" fn interfaces(
    _context: *const c_void,
    _row: *const MIB_IPINTERFACE_ROW,
    _kind: MIB_NOTIFICATION_TYPE,
) {
    if let Some(app) = APP.get() {
        super::network_changed(app, connectivity());
    }
}

/// The system's own reading of the network: offline without internet
/// access, and metered connections (cellular, a set data limit) like
/// cellular.
fn connectivity() -> Network {
    let mut hint = NL_NETWORK_CONNECTIVITY_HINT::default();
    // SAFETY: writes one plain struct.
    if unsafe { GetNetworkConnectivityHint(&mut hint) } != NO_ERROR {
        return Network::Unknown;
    }
    let online = [
        NetworkConnectivityLevelHintInternetAccess,
        NetworkConnectivityLevelHintConstrainedInternetAccess,
    ]
    .contains(&hint.ConnectivityLevel);
    match (
        online,
        hint.ConnectivityCost == NetworkConnectivityCostHintUnrestricted,
    ) {
        (false, _) => Network::Offline,
        (true, true) => Network::Wifi,
        (true, false) => Network::Cellular,
    }
}
