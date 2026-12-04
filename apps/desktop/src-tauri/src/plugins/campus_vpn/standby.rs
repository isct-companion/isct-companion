//! On-demand connecting's side of the helper: while Core has it on, one
//! thread holds the helper's standby connection open and turns each demand
//! into a sign-in. The helper keeps the campus routes on standby only while
//! this connection lives, so the app quitting or crashing takes them away.
//! Whether a demand signs in is Core's (`VpnService::demanded`), and so is
//! whether standby is wanted at all: on the campus network it is not
//! (`VpnService::wants_standby`), so this thread rereads the network when the
//! system says it changed and lets standby go or takes it back. Nothing here
//! polls: the thread waits for a change of on-demand or of the network.
use super::helper::{self, standby_stream};
use app_core::vpn::{VpnError, VpnService};
use std::io::{BufRead, BufReader, Write};
use std::net::{IpAddr, Ipv4Addr, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use tauri::Manager;
use vpn_protocol::{Request, StandbyEvent};

/// How long a helper that cannot hold standby is left before trying again.
const RETRY: Duration = Duration::from_secs(30);

static RUNNING: AtomicBool = AtomicBool::new(false);
/// Raised by every change the thread must look at again; the read loop
/// takes it between the helper's lines.
static NETWORK_CHANGED: AtomicBool = AtomicBool::new(false);
/// Counts changes, for the thread waiting between connections.
static CHANGES: (Mutex<u64>, Condvar) = (Mutex::new(0), Condvar::new());

/// Turns on-demand connecting on or off: the one place that does, so the
/// thread hears it at once.
pub(crate) fn set(app: &tauri::AppHandle, service: &VpnService, on: bool) {
    service.set_on_demand(on);
    changed();
    if on {
        ensure(app.clone());
    }
}

/// The network or on-demand changed.
pub(crate) fn changed() {
    NETWORK_CHANGED.store(true, Ordering::SeqCst);
    let (count, ready) = &CHANGES;
    if let Ok(mut count) = count.lock() {
        *count += 1;
    }
    ready.notify_all();
}

/// The change count now. Taken before looking at the state a wait depends
/// on, so a change while looking is not lost.
fn changes() -> u64 {
    CHANGES.0.lock().map(|count| *count).unwrap_or_default()
}

/// Waits until a change after `seen`, at most `limit` when one is given.
fn wait_for_change(seen: u64, limit: Option<Duration>) {
    let (count, ready) = &CHANGES;
    let Ok(guard) = count.lock() else {
        return;
    };
    let _ = match limit {
        Some(limit) => ready
            .wait_timeout_while(guard, limit, |count| *count == seen)
            .map(|_| ()),
        None => ready.wait_while(guard, |count| *count == seen).map(|_| ()),
    };
}

/// Starts the standby thread unless it runs already. It ends by itself once
/// Core turns on-demand off.
fn ensure(app: tauri::AppHandle) {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        let service = app.state::<Arc<VpnService>>().inner().clone();
        while service.on_demand() {
            let seen = changes();
            if !reread(&app, &service) {
                // On campus: nothing to hold until the device leaves.
                wait_for_change(seen, None);
                continue;
            }
            if let Err(error) = hold(&app, &service) {
                log::warn!("[vpn] standby: {error}");
                wait_for_change(changes(), Some(RETRY));
            }
        }
        RUNNING.store(false, Ordering::SeqCst);
        // A turn-on that came while this thread was ending.
        if service.on_demand() {
            ensure(app);
        }
    });
}

/// Rereads the network; whether standby is wanted now. The card is told when
/// the device joins or leaves campus, so it says why nothing is held.
fn reread(app: &tauri::AppHandle, service: &VpnService) -> bool {
    NETWORK_CHANGED.store(false, Ordering::SeqCst);
    let before = service.on_campus();
    service.network(super::addresses());
    if service.on_campus() != before {
        helper::tell(app, service, service.state(), None);
    }
    service.wants_standby()
}

/// The campus addresses of the hosts standby must leave alone, looked up
/// now: the routes are set from addresses, not names.
fn bypass() -> Vec<Ipv4Addr> {
    let mut addresses: Vec<Ipv4Addr> = VpnService::standby_bypass_hosts()
        .filter_map(|host| (host, 443).to_socket_addrs().ok())
        .flatten()
        .filter_map(|address| match address.ip() {
            IpAddr::V4(address) => Some(address),
            IpAddr::V6(_) => None,
        })
        .collect();
    addresses.sort();
    addresses.dedup();
    addresses
}

/// One standby connection, until the helper or Core ends it. `Ok` when Core
/// turned on-demand off.
fn hold(app: &tauri::AppHandle, service: &Arc<VpnService>) -> Result<(), String> {
    let mut stream = standby_stream().map_err(|error| error.to_string())?;
    let request = Request::Standby { bypass: bypass() };
    let line = serde_json::to_string(&request).map_err(|error| error.to_string())?;
    writeln!(stream, "{line}").map_err(|error| error.to_string())?;
    // Reaching a publisher wakes standby too, at the addresses it has now.
    super::send_publisher_routes(service);
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    let mut tunnel = None;
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => return Err("the helper ended standby".into()),
            Ok(_) => {}
            Err(error) => return Err(error.to_string()),
        }
        // Dropping the connection is how standby is turned off, also on
        // reaching the campus network. The helper's heartbeat paces this
        // read; the changes it looks at were raised by events.
        if !service.on_demand() {
            return Ok(());
        }
        if NETWORK_CHANGED.load(Ordering::SeqCst) && !reread(app, service) {
            return Ok(());
        }
        match serde_json::from_str::<StandbyEvent>(line.trim()) {
            // A tunnel came or went: the helper says so before any check
            // of the app's could.
            Ok(StandbyEvent::Standby { tunnel: now }) => {
                if tunnel.replace(now).is_some_and(|before| before != now) {
                    helper::check(app);
                }
            }
            Ok(StandbyEvent::Demand) => {
                tauri::async_runtime::spawn(demand(app.clone(), service.clone()));
            }
            Ok(StandbyEvent::Failed { detail }) => return Err(detail),
            // An older helper answers with a reply it cannot keep up.
            Err(_) => return Err(format!("unexpected line: {}", line.trim())),
        }
    }
}

/// Something used the campus network with no tunnel up: Core decides
/// whether to sign in, and how the outcome counts.
async fn demand(app: tauri::AppHandle, service: Arc<VpnService>) {
    if !service.demanded(app_core::clock::now()) {
        return;
    }
    // A press or a reconnect in progress is bringing the tunnel up already.
    let Some(_login) = service.begin_login() else {
        return;
    };
    let routing = service.clone();
    let _ =
        tauri::async_runtime::spawn_blocking(move || super::send_publisher_routes(&routing)).await;
    let outcome = match crate::core_ports::core(&app)
        .sessions()
        .campus_vpn_login()
        .await
    {
        // Turned off while signing in: no tunnel behind its back.
        Ok(_) if !service.on_demand() => service.state(),
        Ok(login) => {
            let connecting = service.clone();
            tauri::async_runtime::spawn_blocking(move || connecting.connect(&login.cookie))
                .await
                .unwrap_or_else(|_| service.state())
        }
        Err(error) => service.failed(VpnError::Login(error)),
    };
    let notice = service.demand_finished(&outcome, app_core::clock::now());
    helper::tell(&app, &service, outcome, notice);
}
