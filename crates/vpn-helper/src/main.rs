//! Privileged helper for the IsctCompanion campus VPN.
//!
//! The GUI never runs privileged code: it keeps one connection to this
//! helper's local socket (`session.rs`), sends a start with the F5 session
//! cookie, and the helper runs openconnect with a route hook that installs
//! only campus routes. On macOS it is a launchd daemon on a root:staff 0660
//! Unix socket (`unix.rs`); on Windows a LocalSystem service on a named pipe
//! (`windows.rs`). A production build must also verify the peer's code
//! signature.
//!
//! The helper executes and reports; the app decides. Nothing here runs on a
//! clock while no tunnel is up: openconnect's exit is its output closing,
//! the app's going is its connection closing, and the tunnel's route is the
//! route hook's output (macOS) or a route-change notification (Windows).
//! While a tunnel is up its traffic is sampled (`idle.rs`), as the system
//! has no event for a tunnel going quiet.

mod idle;
mod ondemand;
#[cfg(unix)]
#[path = "unix.rs"]
mod platform;
#[cfg(windows)]
#[path = "windows.rs"]
mod platform;
mod publisher_routes;
mod session;
#[cfg(windows)]
mod windows_net;

use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, SystemTime};
use tokio::sync::{mpsc, watch};
use vpn_protocol::{End, Event, IdleLimits, SessionCookie, Tunnel as Report};

const DEFAULT_SERVER: &str = "apm.nap.gsic.titech.ac.jp";
/// The only subnet sent through the tunnel; the default route stays put.
const CAMPUS_NET: &str = "131.112.0.0";
/// How long openconnect has to bring the campus route up.
const START_WAIT: Duration = Duration::from_secs(30);
/// How long openconnect has to log out once asked to end, before it is
/// killed.
const STOP_WAIT: Duration = Duration::from_secs(5);

#[derive(Clone)]
struct Config {
    socket: PathBuf,
    openconnect: PathBuf,
    script: PathBuf,
    server: String,
    libdirs: Vec<PathBuf>,
    log: PathBuf,
}

/// A running openconnect and what it has reported.
struct Tunnel {
    /// Tells this openconnect's output and timers from a later one's.
    generation: u64,
    child: Child,
    address: Option<String>,
    ifname: Option<String>,
    /// The tunnel's interface index, where openconnect reports one (Windows).
    tun_index: Option<u32>,
    routed: bool,
    expires: Option<i64>,
    /// Reported up: the campus route and the address are both there.
    up: bool,
    idle: IdleLimits,
    /// How the helper is ending it, once it asked openconnect to end.
    ending: Option<End>,
}

struct Inner {
    tunnel: Option<Tunnel>,
    /// How the last tunnel ended, until the next start.
    last_end: Option<End>,
    generation: u64,
    /// The publisher sites' IPv6 addresses (`Command::Routes`), kept across
    /// tunnels: the app sets them, not a connection. Their IPv4 addresses
    /// are in `Routing`, which standby follows too.
    publishers_v6: Vec<Ipv6Addr>,
    /// The open sessions' event channels.
    sessions: Vec<(u64, mpsc::UnboundedSender<Event>)>,
}

impl Inner {
    fn report(&self) -> Report {
        match &self.tunnel {
            Some(tunnel) if tunnel.up => Report::Up {
                address: tunnel.address.clone().unwrap_or_default(),
                expires: tunnel.expires,
            },
            Some(_) => Report::Connecting,
            None => Report::Down {
                end: self.last_end.clone(),
            },
        }
    }

    /// Sends `event` to every session; a closed one is dropped. Called with
    /// the lock held, so events reach each session in the order they
    /// happened.
    fn broadcast(&mut self, event: &Event) {
        self.sessions
            .retain(|(_, events)| events.send(event.clone()).is_ok());
    }

    fn tell_tunnel(&mut self) {
        let event = Event::Tunnel {
            tunnel: self.report(),
        };
        self.broadcast(&event);
    }

    fn tunnel_of(&mut self, generation: u64) -> Option<&mut Tunnel> {
        self.tunnel
            .as_mut()
            .filter(|tunnel| tunnel.generation == generation)
    }
}

/// What standby's routes follow: the tunnel's interface while one is up,
/// and the publishers' IPv4 addresses.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Routing {
    pub(crate) tunnel: Option<u32>,
    pub(crate) publishers: Vec<Ipv4Addr>,
}

struct Shared {
    inner: Mutex<Inner>,
    /// Signalled when a tunnel comes up or goes.
    changed: Condvar,
    routing: watch::Sender<Routing>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Waits on `changed` while `waiting` holds, at most `limit`.
    fn wait_while<'a>(
        &self,
        inner: MutexGuard<'a, Inner>,
        limit: Duration,
        waiting: impl FnMut(&mut Inner) -> bool,
    ) -> MutexGuard<'a, Inner> {
        self.changed
            .wait_timeout_while(inner, limit, waiting)
            .map(|(inner, _)| inner)
            .unwrap_or_else(|poisoned| poisoned.into_inner().0)
    }
}

type State = Arc<Shared>;

fn new_state() -> State {
    Arc::new(Shared {
        inner: Mutex::new(Inner {
            tunnel: None,
            last_end: None,
            generation: 0,
            publishers_v6: Vec::new(),
            sessions: Vec::new(),
        }),
        changed: Condvar::new(),
        routing: watch::Sender::new(Routing::default()),
    })
}

fn main() {
    platform::main();
}

/// A fact openconnect printed that the daemon acts on. Everything else is
/// only logged.
#[derive(Debug, PartialEq, Eq)]
enum Observation {
    Address(String),
    /// The route hook's own `route add` output for the campus net (macOS).
    Route(String),
    /// The Wintun adapter openconnect opened, and its index (Windows).
    Device {
        name: String,
        index: u32,
    },
    /// When the server ends the session (Unix seconds).
    Expires(i64),
    Other,
}

fn observe(line: &str) -> Observation {
    if let Some(rest) = line.strip_prefix("Configured as ") {
        let addr = rest.split(',').next().unwrap_or("").trim().to_string();
        return Observation::Address(addr);
    }
    let route_prefix = format!("add net {CAMPUS_NET}: gateway ");
    if let Some(ifname) = line.strip_prefix(&route_prefix).map(str::trim) {
        return Observation::Route(ifname.to_string());
    }
    // `Using Wintun device 'isct-campus', index 23`
    if let Some((name, index)) = line
        .strip_prefix("Using Wintun device '")
        .and_then(|rest| rest.rsplit_once("', index "))
    {
        if let Ok(index) = index.trim().parse() {
            return Observation::Device {
                name: name.to_string(),
                index,
            };
        }
    }
    if let Some(at) = line
        .strip_prefix("Session authentication will expire at ")
        .and_then(utc_seconds)
    {
        return Observation::Expires(at);
    }
    Observation::Other
}

/// Unix seconds of openconnect's `Tue, 03 Nov 2026 08:55:07 UTC`. The helper
/// runs openconnect with `TZ=UTC`, so the zone is always UTC; another zone is
/// not read rather than read wrong.
fn utc_seconds(text: &str) -> Option<i64> {
    let parts: Vec<&str> = text.split_whitespace().collect();
    let [_, day, month, year, time, "UTC"] = parts.as_slice() else {
        return None;
    };
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let month = MONTHS.iter().position(|name| name == month)? as i64 + 1;
    let (day, year): (i64, i64) = (day.parse().ok()?, year.parse().ok()?);
    let clock: Vec<i64> = time
        .split(':')
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    let [hour, minute, second] = clock.as_slice() else {
        return None;
    };
    // Days from 1970-01-01 for a proleptic Gregorian date (Hinnant's
    // days_from_civil).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hour * 3_600 + minute * 60 + second)
}

/// Applies what openconnect `generation` printed.
fn observed(cfg: &Config, state: &State, generation: u64, observation: Observation) {
    let mut inner = state.lock();
    let Some(tunnel) = inner.tunnel_of(generation) else {
        return;
    };
    match observation {
        Observation::Address(address) => tunnel.address = Some(address),
        Observation::Route(ifname) => {
            tunnel.ifname = Some(ifname);
            tunnel.routed = true;
        }
        Observation::Device { name, index } => {
            tunnel.ifname = Some(name);
            tunnel.tun_index = Some(index);
        }
        Observation::Expires(at) => tunnel.expires = Some(at),
        Observation::Other => return,
    }
    // Up already: a later address or session end is news of its own.
    if tunnel.up {
        inner.tell_tunnel();
        return;
    }
    settle(cfg, state, inner);
}

/// The route table changed (Windows): the campus route may be up now.
#[cfg(windows)]
fn route_changed(cfg: &Config, state: &State) {
    settle(cfg, state, state.lock());
}

/// Reports the tunnel up once openconnect has both its address and the
/// campus route, and from then on routes the publishers through it and
/// watches it for idleness.
fn settle(cfg: &Config, state: &State, mut inner: MutexGuard<'_, Inner>) {
    let Some(tunnel) = inner.tunnel.as_mut() else {
        return;
    };
    platform::confirm_route(tunnel);
    if tunnel.up || !tunnel.routed || tunnel.address.is_none() {
        return;
    }
    tunnel.up = true;
    let (generation, index, idle) = (
        tunnel.generation,
        platform::tunnel_index(tunnel),
        tunnel.idle,
    );
    inner.tell_tunnel();
    state.routing.send_modify(|routing| routing.tunnel = index);
    drop(inner);
    state.changed.notify_all();
    publisher_routes::sync(cfg, state);
    idle::watch(cfg.clone(), state.clone(), generation, idle);
}

/// Starts openconnect with `cookie`, ending any tunnel first. What follows
/// is reported as it happens: up, or down with the reason.
fn start(cfg: &Config, state: &State, cookie: &SessionCookie, idle: IdleLimits) {
    stop(cfg, state, End::Stopped);

    let mut cmd = Command::new(&cfg.openconnect);
    cmd.arg("--protocol=f5")
        .arg("--cookie-on-stdin")
        .arg("--non-inter")
        .arg("--script")
        .arg(&cfg.script);
    if let Err(detail) = platform::prepare(&mut cmd, cfg) {
        return failed(cfg, state, detail);
    }
    cmd.arg(&cfg.server)
        // Its session-expiry line then names UTC, which `utc_seconds` reads.
        .env("TZ", "UTC")
        // The lines `observe` reads are openconnect's untranslated ones.
        .env("LC_ALL", "C")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(error) => return failed(cfg, state, format!("spawn openconnect: {error}")),
    };
    platform::adopt(&child, cfg);
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(cookie.as_str().as_bytes());
        let _ = stdin.write_all(b"\n");
    }
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let generation = {
        let mut inner = state.lock();
        inner.generation += 1;
        let generation = inner.generation;
        inner.tunnel = Some(Tunnel {
            generation,
            child,
            address: None,
            ifname: None,
            tun_index: None,
            routed: false,
            expires: None,
            up: false,
            idle,
            ending: None,
        });
        inner.last_end = None;
        inner.tell_tunnel();
        generation
    };
    // Its standard output closing is openconnect exiting.
    for (stream, exits) in [
        (
            stdout.map(|out| Box::new(out) as Box<dyn Read + Send>),
            true,
        ),
        (
            stderr.map(|err| Box::new(err) as Box<dyn Read + Send>),
            false,
        ),
    ] {
        if let Some(stream) = stream {
            let (cfg, state) = (cfg.clone(), state.clone());
            thread::spawn(move || read_stream(stream, &cfg, &state, generation, exits));
        }
    }
    // One that does not come up in time is reported as failed, so nothing
    // half up stays behind it.
    let (cfg, state) = (cfg.clone(), state.clone());
    thread::spawn(move || {
        let inner = state.wait_while(state.lock(), START_WAIT, |inner| {
            inner.tunnel_of(generation).is_some_and(|tunnel| !tunnel.up)
        });
        let late = inner
            .tunnel
            .as_ref()
            .is_some_and(|tunnel| tunnel.generation == generation && !tunnel.up);
        drop(inner);
        if late {
            let detail = "timeout waiting for openconnect".to_string();
            end_tunnel(&cfg, &state, generation, End::Failed { detail });
        }
    });
}

/// A start that never got as far as openconnect.
fn failed(cfg: &Config, state: &State, detail: String) {
    log(cfg, &detail);
    let mut inner = state.lock();
    inner.last_end = Some(End::Failed { detail });
    inner.tell_tunnel();
}

/// Calls `each` with every line of `reader`. openconnect prints system error
/// messages in the system's code page, not UTF-8; such a line must not end
/// the reading, or every later line, the reason for a failure included, is
/// lost.
fn each_line(reader: impl Read, mut each: impl FnMut(&str)) {
    let mut reader = BufReader::new(reader);
    let mut bytes = Vec::new();
    loop {
        bytes.clear();
        match reader.read_until(b'\n', &mut bytes) {
            Ok(0) | Err(_) => break,
            Ok(_) => each(platform::decode_output(&bytes).trim_end_matches(['\r', '\n'])),
        }
    }
}

fn read_stream(reader: impl Read, cfg: &Config, state: &State, generation: u64, exits: bool) {
    each_line(reader, |line| {
        log(cfg, line);
        observed(cfg, state, generation, observe(line));
    });
    if exits {
        exited(cfg, state, generation);
    }
}

/// openconnect `generation` has exited: its tunnel is gone. One that had
/// come up ended (its session, or a network change) unless the helper ended
/// it; one that never did failed.
fn exited(cfg: &Config, state: &State, generation: u64) {
    let mut inner = state.lock();
    let Some(mut tunnel) = inner
        .tunnel
        .take_if(|tunnel| tunnel.generation == generation)
    else {
        return;
    };
    let status = tunnel.child.wait();
    // A killed openconnect skips its hook's disconnect; what it left behind
    // must not outlive it.
    platform::after_stop(cfg);
    let end = tunnel.ending.take().unwrap_or_else(|| match status {
        _ if tunnel.up => End::Exited,
        Ok(status) => End::Failed {
            detail: format!("openconnect exited: {status}"),
        },
        Err(error) => End::Failed {
            detail: format!("openconnect: {error}"),
        },
    });
    log(cfg, &format!("tunnel down: {end:?}"));
    inner.last_end = Some(end);
    inner.tell_tunnel();
    state.routing.send_modify(|routing| routing.tunnel = None);
    drop(inner);
    state.changed.notify_all();
    // The publisher routes and IPv6 refusals go with the tunnel.
    publisher_routes::sync(cfg, state);
}

/// Ends whatever tunnel is up, reported as `end`.
fn stop(cfg: &Config, state: &State, end: End) {
    let generation = state.lock().tunnel.as_ref().map(|tunnel| tunnel.generation);
    if let Some(generation) = generation {
        end_tunnel(cfg, state, generation, end);
    }
}

/// Asks openconnect `generation` to end, which logs out and runs the hook's
/// disconnect, and returns once it has gone: killed if it does not end in
/// time, and given up on if even then its output stays open.
fn end_tunnel(cfg: &Config, state: &State, generation: u64, end: End) {
    let pid = {
        let mut inner = state.lock();
        let Some(tunnel) = inner.tunnel_of(generation) else {
            return;
        };
        tunnel.ending.get_or_insert(end);
        tunnel.child.id()
    };
    platform::terminate(pid, cfg);
    let alive = |inner: &mut Inner| inner.tunnel_of(generation).is_some();
    let mut inner = state.wait_while(state.lock(), STOP_WAIT, alive);
    if let Some(tunnel) = inner.tunnel_of(generation) {
        let _ = tunnel.child.kill();
        inner = state.wait_while(inner, STOP_WAIT, alive);
    }
    let stuck = inner.tunnel_of(generation).is_some();
    drop(inner);
    if stuck {
        log(cfg, "openconnect's output stayed open after it was killed");
        exited(cfg, state, generation);
    }
}

/// The file this helper runs from, links resolved, for the app to tell its
/// own helper from another copy's (`Event::Hello`'s `program`). A file
/// deleted since it started does not resolve and is sent as launched.
fn own_program() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let exe = std::fs::canonicalize(&exe).unwrap_or(exe);
    Some(exe.to_string_lossy().into_owned())
}

fn log(cfg: &Config, msg: &str) {
    let ts = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // One write, so the stdout and stderr readers do not interleave a line.
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&cfg.log) {
        let _ = f.write_all(format!("{ts} {msg}\n").as_bytes());
    }
}

/// The daemon's arguments over the platform's installed defaults.
fn parse_args(args: impl IntoIterator<Item = String>) -> Config {
    let mut cfg = platform::defaults();
    let args: Vec<String> = args.into_iter().collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--socket" if i + 1 < args.len() => {
                i += 1;
                cfg.socket = args[i].clone().into();
            }
            "--openconnect" if i + 1 < args.len() => {
                i += 1;
                cfg.openconnect = args[i].clone().into();
            }
            "--script" if i + 1 < args.len() => {
                i += 1;
                cfg.script = args[i].clone().into();
            }
            "--server" if i + 1 < args.len() => {
                i += 1;
                cfg.server = args[i].clone();
            }
            "--libdir" if i + 1 < args.len() => {
                i += 1;
                cfg.libdirs.push(args[i].clone().into());
            }
            "--log" if i + 1 < args.len() => {
                i += 1;
                cfg.log = args[i].clone().into();
            }
            _ => {}
        }
        i += 1;
    }
    cfg
}

#[cfg(test)]
#[path = "tests/helper.rs"]
mod tests;
