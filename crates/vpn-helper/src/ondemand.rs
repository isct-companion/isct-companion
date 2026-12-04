//! On-demand standby: while a session holds it (`Command::Standby`), the
//! campus routes point at a standby interface this helper owns, so the
//! first connection to campus needs no tunnel yet. A userspace TCP/IP stack
//! (ipstack) accepts it, the app is told (`Event::Demand`) and signs in, and
//! once openconnect's own tunnel is up each held connection is dialled again
//! from a socket bound to that tunnel. The original packets carry the
//! standby address, not the one F5 assigns later, so they are never
//! forwarded as they are. openconnect keeps its own interface on both
//! systems.
//!
//! While a tunnel is up the standby routes are withdrawn and new connections
//! use the tunnel directly; when it ends they come back. Standby follows the
//! tunnel and the publisher list as they change (`Routing`), and ends with
//! `Command::Release` or the session that holds it.

use super::{log, platform, publisher_routes, Config, Routing, State};
use ipstack::{IpStack, IpStackConfig, IpStackStream, IpStackTcpStream, IpStackUdpStream};
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot, watch};
use vpn_protocol::Event;

/// The campus network the tunnel carries, as `CAMPUS_NET` names it.
const CAMPUS: (Ipv4Addr, u8) = (Ipv4Addr::new(131, 112, 0, 0), 16);
/// The standby interface's own address: the IPv4 dummy address (RFC 7600),
/// which no network assigns, unlike 198.18/15 (Clash's fake IPs) or
/// 100.64/10 (Tailscale).
pub(crate) const STANDBY_ADDRESS: Ipv4Addr = Ipv4Addr::new(192, 0, 0, 8);
pub(crate) const STANDBY_MTU: u16 = 1400;
/// How long a held connection waits for the sign-in and the tunnel.
const FLOW_WAIT: Duration = Duration::from_secs(45);
const DIAL_WAIT: Duration = Duration::from_secs(15);
/// Connections arriving within this of a demand are told with it: a page
/// opens several at once. The app decides whether each demand signs in.
const DEMAND_EVERY: Duration = Duration::from_secs(15);

/// The standby interface, as the route calls name it.
pub(crate) struct StandbyIf {
    pub(crate) name: String,
    /// Windows routes by index; macOS's `route` takes the name.
    #[cfg(windows)]
    pub(crate) index: u32,
}

/// The campus network without `bypass`, as the fewest prefixes. Addresses
/// outside it are ignored: no standby route could capture them.
pub(crate) fn standby_prefixes(bypass: &[Ipv4Addr]) -> Vec<(Ipv4Addr, u8)> {
    fn cover(net: u32, len: u8, bypass: &[u32], out: &mut Vec<(Ipv4Addr, u8)>) {
        let mask = if len == 0 { 0 } else { u32::MAX << (32 - len) };
        if !bypass.iter().any(|host| host & mask == net) {
            out.push((Ipv4Addr::from(net), len));
            return;
        }
        if len == 32 {
            return;
        }
        cover(net, len + 1, bypass, out);
        cover(net | 1 << (31 - len), len + 1, bypass, out);
    }
    let hosts: Vec<u32> = bypass.iter().map(|host| u32::from(*host)).collect();
    let mut out = Vec::new();
    cover(u32::from(CAMPUS.0), CAMPUS.1, &hosts, &mut out);
    out
}

/// The session whose standby runs; dropping `stop` ends it.
struct Holder {
    session: u64,
    _stop: oneshot::Sender<()>,
}

/// One standby at a time. A newer session's takes over: the older one is
/// told to stop, and the newer one sets up once it has torn down (`ACTIVE`).
static HOLDER: Mutex<Option<Holder>> = Mutex::new(None);
static ACTIVE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Starts standby for `session`, its demands told on `events`.
pub(crate) fn hold(
    cfg: &Config,
    state: &State,
    session: u64,
    bypass: Vec<Ipv4Addr>,
    events: mpsc::UnboundedSender<Event>,
) {
    let (stop, stopped) = oneshot::channel();
    let previous = HOLDER
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .replace(Holder {
            session,
            _stop: stop,
        });
    drop(previous);
    tokio::spawn(run(cfg.clone(), state.clone(), bypass, events, stopped));
}

/// Ends `session`'s standby, if it holds one.
pub(crate) fn release(session: u64) {
    let mut holder = HOLDER
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if holder
        .as_ref()
        .is_some_and(|holder| holder.session == session)
    {
        *holder = None;
    }
}

/// Serves one standby until it is stopped. Every way out removes the routes.
async fn run(
    cfg: Config,
    state: State,
    bypass: Vec<Ipv4Addr>,
    events: mpsc::UnboundedSender<Event>,
    mut stopped: oneshot::Receiver<()>,
) {
    let _active = ACTIVE.lock().await;
    // Taken over or released while the last one tore down.
    if !matches!(stopped.try_recv(), Err(oneshot::error::TryRecvError::Empty)) {
        return;
    }
    let failed = |detail: String| {
        log(&cfg, &detail);
        let _ = events.send(Event::StandbyFailed { detail });
    };
    let device = match platform::standby_device(&cfg) {
        Ok(device) => device,
        Err(error) => return failed(format!("standby interface: {error}")),
    };
    let interface = match platform::standby_interface(&device) {
        Ok(interface) => interface,
        Err(error) => return failed(format!("standby interface: {error}")),
    };
    let prefixes = standby_prefixes(&bypass);
    log(
        &cfg,
        &format!(
            "standby on {} ({} routes, {} bypassed)",
            interface.name,
            prefixes.len(),
            bypass.len()
        ),
    );
    // What standby routes now: the campus prefixes and each publisher's
    // address while no tunnel is up, nothing while one is. Only the
    // difference from what is installed is applied.
    let mut installed: Vec<(Ipv4Addr, u8)> = Vec::new();
    let mut route = |routing: &Routing| {
        let mut wanted = Vec::new();
        if routing.tunnel.is_none() {
            wanted.extend(prefixes.iter().copied());
            wanted.extend(routing.publishers.iter().map(|ip| (*ip, 32)));
        }
        tokio::task::block_in_place(|| {
            for (net, len) in installed.clone() {
                if !wanted.contains(&(net, len)) {
                    // Removal goes on past a failure, so nothing stays behind.
                    if let Err(error) = platform::delete_standby_route(net, len, &interface) {
                        log(&cfg, &format!("standby route {net}/{len}: {error}"));
                    }
                    installed.retain(|route| *route != (net, len));
                }
            }
            for (net, len) in wanted {
                if !installed.contains(&(net, len)) {
                    platform::add_standby_route(net, len, &interface)?;
                    installed.push((net, len));
                }
            }
            Ok::<(), String>(())
        })
    };

    let mut config = IpStackConfig::default();
    config.mtu_unchecked(STANDBY_MTU);
    let mut stack = IpStack::new(config, device);
    let accepting = {
        let (cfg, state, events) = (cfg.clone(), state.clone(), events.clone());
        tokio::spawn(async move {
            let mut last_demand: Option<Instant> = None;
            while let Ok(stream) = stack.accept().await {
                let up = state.routing.borrow().tunnel.is_some();
                if !up && last_demand.is_none_or(|at| at.elapsed() >= DEMAND_EVERY) {
                    last_demand = Some(Instant::now());
                    let _ = events.send(Event::Demand);
                }
                let tunnel = state.routing.subscribe();
                match stream {
                    IpStackStream::Tcp(stream) => {
                        log(&cfg, &format!("standby held tcp to {}", stream.peer_addr()));
                        tokio::spawn(relay_tcp(stream, tunnel));
                    }
                    IpStackStream::Udp(stream) => {
                        log(&cfg, &format!("standby held udp to {}", stream.peer_addr()));
                        tokio::spawn(relay_udp(stream, tunnel));
                    }
                    // ICMP and the like only ask for the tunnel; once it is
                    // up they take its routes.
                    _ => {}
                }
            }
            log(&cfg, "standby stack stopped");
        })
    };
    publisher_routes::STANDBY.store(true, Ordering::SeqCst);
    tokio::task::block_in_place(|| publisher_routes::sync(&cfg, &state));
    let mut routing = state.routing.subscribe();
    let mut outcome = route(&routing.borrow_and_update().clone());
    while outcome.is_ok() {
        tokio::select! {
            _ = &mut stopped => break,
            changed = routing.changed() => {
                if changed.is_err() {
                    break;
                }
                outcome = route(&routing.borrow_and_update().clone());
            }
        }
    }
    accepting.abort();
    if let Err(error) = route(&Routing {
        tunnel: Some(0),
        publishers: Vec::new(),
    }) {
        log(&cfg, &format!("standby route: {error}"));
    }
    publisher_routes::STANDBY.store(false, Ordering::SeqCst);
    tokio::task::block_in_place(|| publisher_routes::sync(&cfg, &state));
    match outcome {
        Ok(()) => log(&cfg, "standby ended"),
        Err(error) => failed(format!("standby route: {error}")),
    }
}

/// The tunnel's interface once it is up, or `None` when it did not come up
/// within `FLOW_WAIT`.
async fn tunnel(mut routing: watch::Receiver<Routing>) -> Option<u32> {
    let found = tokio::time::timeout(
        FLOW_WAIT,
        routing.wait_for(|routing| routing.tunnel.is_some()),
    )
    .await;
    match found {
        Ok(Ok(routing)) => routing.tunnel,
        _ => None,
    }
}

/// A socket bound to the tunnel, so its packets never loop back into
/// standby whatever the routes say at the moment.
fn bound_socket(kind: socket2::Type, index: u32) -> std::io::Result<socket2::Socket> {
    let socket = socket2::Socket::new(socket2::Domain::IPV4, kind, None)?;
    platform::bind_to_interface(&socket, index)?;
    socket.set_nonblocking(true)?;
    Ok(socket)
}

async fn relay_tcp(mut stream: IpStackTcpStream, routing: watch::Receiver<Routing>) {
    let Some(index) = tunnel(routing).await else {
        return;
    };
    let dial = async {
        let socket = bound_socket(socket2::Type::STREAM, index)?;
        let socket = tokio::net::TcpSocket::from_std_stream(socket.into());
        socket.connect(stream.peer_addr()).await
    };
    let Ok(Ok(mut upstream)) = tokio::time::timeout(DIAL_WAIT, dial).await else {
        return;
    };
    let _ = tokio::io::copy_bidirectional(&mut stream, &mut upstream).await;
}

/// One datagram flow: ipstack ends the stream after its UDP timeout.
async fn relay_udp(mut stream: IpStackUdpStream, routing: watch::Receiver<Routing>) {
    let Some(index) = tunnel(routing).await else {
        return;
    };
    let peer: SocketAddr = stream.peer_addr();
    let open = || -> std::io::Result<tokio::net::UdpSocket> {
        let socket = bound_socket(socket2::Type::DGRAM, index)?;
        socket.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)).into())?;
        tokio::net::UdpSocket::from_std(socket.into())
    };
    let Ok(upstream) = open() else {
        return;
    };
    if upstream.connect(peer).await.is_err() {
        return;
    }
    let mut out = vec![0u8; usize::from(STANDBY_MTU)];
    let mut back = vec![0u8; usize::from(STANDBY_MTU)];
    loop {
        tokio::select! {
            read = stream.read(&mut out) => match read {
                Ok(0) | Err(_) => return,
                Ok(n) => if upstream.send(&out[..n]).await.is_err() { return },
            },
            received = upstream.recv(&mut back) => match received {
                Ok(n) => if stream.write_all(&back[..n]).await.is_err() { return },
                Err(_) => return,
            },
        }
    }
}

#[cfg(test)]
#[path = "tests/ondemand.rs"]
mod tests;
