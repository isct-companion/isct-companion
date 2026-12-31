//! Suspend and resume, connectivity, interface and clock changes from Win32 and
//! WinRT.
use app_core::sync::Network;
use std::ffi::c_void;
use windows::core::{w, PCWSTR};
use windows::Networking::Connectivity::{
    NetworkConnectivityLevel, NetworkCostType, NetworkInformation, NetworkStatusChangedEventHandler,
};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, NO_ERROR, WPARAM};
use windows::Win32::NetworkManagement::IpHelper::{
    NotifyIpInterfaceChange, MIB_IPINTERFACE_ROW, MIB_NOTIFICATION_TYPE,
};
use windows::Win32::Networking::WinSock::AF_UNSPEC;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{
    PowerRegisterSuspendResumeNotification, DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW,
    DEVICE_NOTIFY_CALLBACK, MSG, PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND, WINDOW_EX_STYLE,
    WINDOW_STYLE, WM_TIMECHANGE, WNDCLASSW,
};

pub(super) fn watch() {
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
    // Connectivity can settle after an interface has already come up.
    let status = NetworkStatusChangedEventHandler::new(|_| {
        report_network();
        Ok(())
    });
    if let Err(error) = NetworkInformation::NetworkStatusChanged(&status) {
        log::error!("[network] connectivity changes are not reported: {error}");
    }
    let mut handle = HANDLE::default();
    // SAFETY: the callback has process lifetime and no borrowed context.
    let network =
        unsafe { NotifyIpInterfaceChange(AF_UNSPEC, Some(interfaces), None, false, &mut handle) };
    if network != NO_ERROR {
        log::error!("[network] interface changes are not reported: {network:?}");
    }
    report_network();
    if let Err(error) = std::thread::Builder::new()
        .name("clock-changes".into())
        .spawn(watch_clock)
    {
        log::error!("[clock] clock changes are not reported: {error}");
    }
}

/// `WM_TIMECHANGE` is broadcast to top-level windows only, so a hidden one
/// (a message-only window would miss it) receives it on its own thread.
fn watch_clock() {
    // SAFETY: the class and window live for the process on this thread,
    // which runs their message loop until the process exits.
    unsafe {
        let instance = match GetModuleHandleW(PCWSTR::null()) {
            Ok(module) => module.into(),
            Err(error) => {
                log::error!("[clock] clock changes are not reported: {error}");
                return;
            }
        };
        let class = w!("IsctCompanionClockChanges");
        let window_class = WNDCLASSW {
            lpfnWndProc: Some(clock_window),
            hInstance: instance,
            lpszClassName: class,
            ..Default::default()
        };
        if RegisterClassW(&window_class) == 0 {
            log::error!(
                "[clock] clock changes are not reported: {}",
                windows::core::Error::from_thread()
            );
            return;
        }
        if let Err(error) = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class,
            PCWSTR::null(),
            WINDOW_STYLE::default(),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        ) {
            log::error!("[clock] clock changes are not reported: {error}");
            return;
        }
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&message);
        }
    }
}

unsafe extern "system" fn clock_window(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_TIMECHANGE {
        super::clock_changed();
    }
    // SAFETY: forwards this window's own message unchanged.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

unsafe extern "system" fn power(
    _context: *const c_void,
    kind: u32,
    _setting: *const c_void,
) -> u32 {
    match kind {
        PBT_APMSUSPEND => super::power_changed(true),
        PBT_APMRESUMEAUTOMATIC => super::power_changed(false),
        _ => {}
    }
    NO_ERROR.0
}

unsafe extern "system" fn interfaces(
    _context: *const c_void,
    _row: *const MIB_IPINTERFACE_ROW,
    _kind: MIB_NOTIFICATION_TYPE,
) {
    super::report_path(app_core::sync::Hint::NetworkPath);
}

fn report_network() {
    super::network_changed(connectivity().unwrap_or(Network::Unknown));
}

fn connectivity() -> windows::core::Result<Network> {
    let profile = match NetworkInformation::GetInternetConnectionProfile() {
        Ok(profile) => profile,
        // WinRT returns a null profile when disconnected.
        Err(error) if error.code() == windows::core::Error::empty().code() => {
            return Ok(Network::Offline)
        }
        Err(error) => return Err(error),
    };
    Ok(match profile.GetNetworkConnectivityLevel()? {
        NetworkConnectivityLevel::None => Network::Offline,
        NetworkConnectivityLevel::InternetAccess
        | NetworkConnectivityLevel::ConstrainedInternetAccess => {
            match profile.GetConnectionCost()?.NetworkCostType()? {
                NetworkCostType::Unrestricted => Network::Wifi,
                NetworkCostType::Fixed | NetworkCostType::Variable => Network::Cellular,
                _ => Network::Unknown,
            }
        }
        _ => Network::Unknown,
    })
}
