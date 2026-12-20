//! Where the campus printer listens: lpd://172.20.83.212/kyocera. It is
//! reached from ScienceTokyo Wi-Fi; ScienceTokyoX and the campus VPN do not
//! reach it, even with a route to it through the tunnel.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};

pub(crate) const QUEUE: &str = "kyocera";
/// The campus device on the standard LPD port.
pub const ADDRESS: SocketAddr =
    SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::new(172, 20, 83, 212), 515));
