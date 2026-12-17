//! Wi-Fi on macOS: CoreWLAN, `networksetup` and the routing socket.
use crate::{shell, CommandError};
use app_core::campus_wifi::{PASSPHRASE, SSID};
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

pub(super) fn join(interface: &str) -> Result<(), CommandError> {
    let output = Command::new("/usr/sbin/networksetup")
        .args(["-setairportnetwork", interface, SSID, PASSPHRASE])
        .output()
        .map_err(|error| format!("Could not run networksetup: {error}"))?;
    // networksetup reports most failures on stdout with exit status 0.
    let message = String::from_utf8_lossy(&output.stdout).trim().to_string();
    match (output.status.success(), message.is_empty()) {
        (true, true) => Ok(()),
        (_, false) => Err(message.into()),
        (false, true) => Err(format!("networksetup: {}", output.status).into()),
    }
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
    pub(super) fn new() -> Result<Self, CommandError> {
        let socket = Socket::new(
            Domain::from(libc::AF_ROUTE),
            Type::RAW,
            Some(Protocol::from(libc::AF_INET)),
        )
        .map_err(shell)?;
        socket.set_nonblocking(true).map_err(shell)?;
        // SAFETY: the owned socket keeps the same open descriptor until AsyncFd drops it.
        unsafe { AsyncFd::register_with_interest(socket, Interest::READABLE) }
            .map(Self)
            .map_err(shell)
    }

    pub(super) async fn next(&mut self) -> Result<(), CommandError> {
        // Every Darwin route message starts with length, version and type.
        let mut header = [0; 4];
        loop {
            let read = self
                .0
                .async_io(Interest::READABLE, |mut socket| socket.read(&mut header))
                .await
                .map_err(shell)?;
            if read == header.len() && i32::from(header[3]) == libc::RTM_NEWADDR {
                return Ok(());
            }
        }
    }
}
