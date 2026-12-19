//! Wi-Fi on Windows: the WLAN API and the IP helper. Nothing here reads an
//! SSID or lists networks, which would need the location permission.
use app_core::campus_wifi::{WifiError, PASSPHRASE, SSID};
use std::{
    ffi::c_void,
    net::Ipv4Addr,
    sync::{
        mpsc::{channel, Sender},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio::sync::Notify;
use windows::{
    core::{w, GUID, HSTRING, PCWSTR},
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, HANDLE, WIN32_ERROR},
        NetworkManagement::{
            IpHelper::{
                CancelMibChangeNotify2, NotifyUnicastIpAddressChange, MIB_NOTIFICATION_TYPE,
                MIB_UNICASTIPADDRESS_ROW,
            },
            WiFi::{
                dot11_BSS_type_infrastructure, wlan_connection_mode_profile,
                wlan_interface_state_connected, wlan_notification_acm_connection_attempt_fail,
                wlan_notification_acm_connection_complete, wlan_notification_acm_scan_complete,
                wlan_notification_acm_scan_fail, WlanCloseHandle, WlanConnect, WlanEnumInterfaces,
                WlanFreeMemory, WlanOpenHandle, WlanRegisterNotification, WlanScan, WlanSetProfile,
                L2_NOTIFICATION_DATA, WLAN_API_VERSION_2_0, WLAN_CONNECTION_NOTIFICATION_DATA,
                WLAN_CONNECTION_PARAMETERS, WLAN_INTERFACE_INFO_LIST, WLAN_NOTIFICATION_ACM,
                WLAN_NOTIFICATION_SOURCE_ACM, WLAN_PROFILE_USER, WLAN_REASON_CODE_SUCCESS,
                WLAN_REASON_CODE_USER_CANCELLED,
            },
        },
        Networking::WinSock::AF_INET,
        System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ},
    },
};

fn check(status: u32) -> Result<(), WifiError> {
    WIN32_ERROR(status).ok().map_err(system)
}

fn system(error: windows::core::Error) -> WifiError {
    WifiError::System(error.to_string())
}

/// A WLAN service session.
struct Wlan(HANDLE);

impl Wlan {
    fn open() -> Result<Self, WifiError> {
        let (mut version, mut handle) = (0, HANDLE::default());
        // SAFETY: both out pointers are live locals.
        check(unsafe { WlanOpenHandle(WLAN_API_VERSION_2_0, None, &mut version, &mut handle) })?;
        Ok(Self(handle))
    }

    /// The connected Wi-Fi adapter, otherwise the first one.
    fn interface(&self) -> Option<GUID> {
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        // SAFETY: on success the service returns `dwNumberOfItems` entries in
        // one allocation, read before it is freed.
        unsafe {
            check(WlanEnumInterfaces(self.0, None, &mut list)).ok()?;
            let first = std::ptr::addr_of!((*list).InterfaceInfo).cast();
            let found: &[windows::Win32::NetworkManagement::WiFi::WLAN_INTERFACE_INFO] =
                std::slice::from_raw_parts(first, (*list).dwNumberOfItems as usize);
            let guid = found
                .iter()
                .find(|entry| entry.isState == wlan_interface_state_connected)
                .or(found.first())
                .map(|entry| entry.InterfaceGuid);
            WlanFreeMemory(list.cast());
            guid
        }
    }
}

impl Drop for Wlan {
    fn drop(&mut self) {
        // SAFETY: the handle is open and owned here. Closing it also ends its
        // notification callbacks.
        unsafe { WlanCloseHandle(self.0, None) };
    }
}

/// Adapter name of the Wi-Fi interface: its GUID in braces.
pub(super) fn interface() -> Option<String> {
    let guid = Wlan::open().ok()?.interface()?;
    Some(format!("{{{guid:?}}}"))
}

/// What the WLAN service reports while `join` waits.
enum Report {
    Scanned,
    /// An attempt to join ScienceTokyo ended with this WLAN reason code.
    Connection(u32),
}

/// Saves the network for this user when the system has none of that name, then
/// joins it. The service answers at once and reports the result later.
pub(super) fn join(interface: &str) -> Result<(), WifiError> {
    let guid = GUID::try_from(interface.trim_matches(['{', '}']))
        .map_err(|error| WifiError::System(format!("adapter {interface}: {error:?}")))?;
    let (sender, reports) = channel::<Report>();
    // Declared before the session, so it outlives the callbacks using it.
    let sender = Box::new(sender);
    let wlan = Wlan::open()?;
    let ssid = HSTRING::from(SSID);
    let profile = HSTRING::from(profile());
    let mut reason = 0;
    // SAFETY: the strings and parameters outlive the calls, and `sender`
    // outlives the session that calls back with it.
    unsafe {
        check(WlanRegisterNotification(
            wlan.0,
            WLAN_NOTIFICATION_SOURCE_ACM,
            false,
            Some(report),
            Some(std::ptr::from_ref(&*sender).cast()),
            None,
            None,
        ))?;
        let saved = WlanSetProfile(
            wlan.0,
            &guid,
            WLAN_PROFILE_USER,
            &profile,
            PCWSTR::null(),
            false,
            None,
            &mut reason,
        );
        // A profile the person already has is theirs to keep.
        if saved != ERROR_ALREADY_EXISTS.0 {
            check(saved)?;
        }
        // While on another network the last scan can be missing this one, and
        // connecting would drop that network only to find no access point.
        // Drivers finish a scan within 4 s; without one, connecting still may work.
        if WlanScan(wlan.0, &guid, None, None, None) == 0 {
            let _ = reports.recv_timeout(Duration::from_secs(5));
        }
        check(WlanConnect(
            wlan.0,
            &guid,
            &WLAN_CONNECTION_PARAMETERS {
                wlanConnectionMode: wlan_connection_mode_profile,
                strProfile: PCWSTR(ssid.as_ptr()),
                dot11BssType: dot11_BSS_type_infrastructure,
                ..Default::default()
            },
            None,
        ))?;
    }
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match reports.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            // Windows may already have been joining by itself; this join
            // replaces that attempt, which then ends as cancelled.
            Ok(Report::Scanned | Report::Connection(WLAN_REASON_CODE_USER_CANCELLED)) => {}
            Ok(Report::Connection(WLAN_REASON_CODE_SUCCESS)) => return Ok(()),
            Ok(Report::Connection(reason)) => {
                return Err(WifiError::Join(format!("WLAN reason {reason:#x}")))
            }
            Err(_) => return Err(WifiError::Join("no connection result within 30 s".into())),
        }
    }
}

unsafe extern "system" fn report(data: *mut L2_NOTIFICATION_DATA, context: *mut c_void) {
    // SAFETY: the service passes a live notification, whose payload for the
    // two connection codes is a WLAN_CONNECTION_NOTIFICATION_DATA; `context`
    // is the sender `join` keeps until its session is closed.
    unsafe {
        let data = &*data;
        let code = WLAN_NOTIFICATION_ACM(data.NotificationCode as i32);
        let report = if code == wlan_notification_acm_scan_complete
            || code == wlan_notification_acm_scan_fail
        {
            Report::Scanned
        } else if !data.pData.is_null()
            && (code == wlan_notification_acm_connection_complete
                || code == wlan_notification_acm_connection_attempt_fail)
        {
            let result = &*data.pData.cast::<WLAN_CONNECTION_NOTIFICATION_DATA>();
            // Another network's attempt, cut short by this join, reports too.
            let profile = String::from_utf16_lossy(&result.strProfileName);
            if profile.split('\0').next() != Some(SSID) {
                return;
            }
            Report::Connection(result.wlanReasonCode)
        } else {
            return;
        };
        let _ = (*context.cast::<Sender<Report>>()).send(report);
    }
}

fn profile() -> String {
    format!(
        r#"<?xml version="1.0"?>
<WLANProfile xmlns="http://www.microsoft.com/networking/WLAN/profile/v1">
  <name>{SSID}</name>
  <SSIDConfig><SSID><name>{SSID}</name></SSID></SSIDConfig>
  <connectionType>ESS</connectionType>
  <connectionMode>auto</connectionMode>
  <MSM><security>
    <authEncryption>
      <authentication>WPA2PSK</authentication>
      <encryption>AES</encryption>
      <useOneX>false</useOneX>
    </authEncryption>
    <sharedKey>
      <keyType>passPhrase</keyType>
      <protected>false</protected>
      <keyMaterial>{PASSPHRASE}</keyMaterial>
    </sharedKey>
  </security></MSM>
</WLANProfile>"#
    )
}

/// The DNS server the interface's DHCP lease names, whatever server the person
/// set for the adapter. `GetAdaptersAddresses` reports only the one in use.
pub(super) fn lease_dns(interface: &str) -> Option<Ipv4Addr> {
    let key = HSTRING::from(format!(
        r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces\{interface}"
    ));
    let mut value = [0u16; 256];
    let mut size = std::mem::size_of_val(&value) as u32;
    // SAFETY: `size` is the buffer's length in bytes.
    unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            &key,
            w!("DhcpNameServer"),
            RRF_RT_REG_SZ,
            None,
            Some(value.as_mut_ptr().cast()),
            Some(&mut size),
        )
    }
    .ok()
    .ok()?;
    // Servers are separated by spaces; the text ends at the NUL.
    String::from_utf16_lossy(&value)
        .split([' ', '\0'])
        .next()?
        .parse()
        .ok()
}

/// IPv4 addresses added to or removed from any interface.
pub(super) struct AddressChanges {
    registration: HANDLE,
    changed: Arc<Notify>,
}

// SAFETY: the registration is a process-wide handle, usable from any thread.
unsafe impl Send for AddressChanges {}

impl AddressChanges {
    pub(super) fn new() -> Result<Self, WifiError> {
        let mut changes = Self {
            registration: HANDLE::default(),
            changed: Arc::new(Notify::new()),
        };
        // SAFETY: `changed` outlives the registration, which `drop` cancels.
        unsafe {
            NotifyUnicastIpAddressChange(
                AF_INET,
                Some(address_changed),
                Some(Arc::as_ptr(&changes.changed).cast()),
                false,
                &mut changes.registration,
            )
        }
        .ok()
        .map_err(system)?;
        Ok(changes)
    }
}

impl app_core::campus_wifi::AddressChanges for AddressChanges {
    async fn next(&mut self) -> Result<(), WifiError> {
        self.changed.notified().await;
        Ok(())
    }
}

impl Drop for AddressChanges {
    fn drop(&mut self) {
        if !self.registration.is_invalid() {
            // SAFETY: registered by `new`. It returns once running callbacks end.
            let _ = unsafe { CancelMibChangeNotify2(self.registration) };
        }
    }
}

unsafe extern "system" fn address_changed(
    context: *const c_void,
    _row: *const MIB_UNICASTIPADDRESS_ROW,
    _kind: MIB_NOTIFICATION_TYPE,
) {
    // SAFETY: `context` is the Notify `AddressChanges` keeps until it cancels.
    unsafe { &*context.cast::<Notify>() }.notify_one();
}
