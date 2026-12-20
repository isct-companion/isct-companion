//! Wi-Fi on macOS: CoreWLAN, `networksetup` and the routing socket.
use app_core::campus_wifi::{WifiError, PASSPHRASE, SSID};
use objc2_core_wlan::CWWiFiClient;
use socket2::{Domain, Protocol, Socket, Type};
use std::{io::Read, net::Ipv4Addr, process::Command};
use tokio::io::{unix::AsyncFd, Interest};

/// BSD name of the Wi-Fi interface, e.g. `en0`.
pub(super) fn interface() -> Option<String> {
    // SAFETY: CoreWLAN getters without side effects; reading the interface
    // name needs no location permission (only SSID/BSSID do).
    unsafe {
        CWWiFiClient::sharedWiFiClient()
            .interface()?
            .interfaceName()
            .map(|name| name.to_string())
    }
}

pub(super) fn join(interface: &str) -> Result<(), WifiError> {
    let output = Command::new("/usr/sbin/networksetup")
        .args(["-setairportnetwork", interface, SSID, PASSPHRASE])
        .output()
        .map_err(|error| WifiError::Join(format!("networksetup: {error}")))?;
    // networksetup reports most failures on stdout with exit status 0.
    let message = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if output.status.success() && message.is_empty() {
        return Ok(());
    }
    Err(WifiError::Join(format!(
        "networksetup {}: {message}",
        output.status
    )))
}

/// The DNS server the interface's DHCP lease names.
pub(super) fn lease_dns(interface: &str) -> Option<Ipv4Addr> {
    let output = Command::new("/usr/sbin/ipconfig")
        .args(["getoption", interface, "domain_name_server"])
        .output()
        .ok()?;
    String::from_utf8_lossy(&output.stdout).trim().parse().ok()
}

/// Addresses added to any interface, from the routing socket.
pub(super) struct AddressChanges(AsyncFd<Socket>);

impl AddressChanges {
    pub(super) fn new() -> Result<Self, WifiError> {
        let socket = Socket::new(
            Domain::from(libc::AF_ROUTE),
            Type::RAW,
            Some(Protocol::from(libc::AF_INET)),
        )
        .map_err(system)?;
        socket.set_nonblocking(true).map_err(system)?;
        // SAFETY: the owned socket keeps the same open descriptor until AsyncFd drops it.
        unsafe { AsyncFd::register_with_interest(socket, Interest::READABLE) }
            .map(Self)
            .map_err(system)
    }
}

impl app_core::campus_wifi::AddressChanges for AddressChanges {
    async fn next(&mut self) -> Result<(), WifiError> {
        // Every Darwin route message starts with length, version and type.
        let mut header = [0; 4];
        loop {
            let read = self
                .0
                .async_io(Interest::READABLE, |mut socket| socket.read(&mut header))
                .await
                .map_err(system)?;
            if read == header.len() && i32::from(header[3]) == libc::RTM_NEWADDR {
                return Ok(());
            }
        }
    }
}

fn system(error: impl std::fmt::Display) -> WifiError {
    WifiError::System(format!("routing socket: {error}"))
}
