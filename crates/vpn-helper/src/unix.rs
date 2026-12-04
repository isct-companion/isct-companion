//! The macOS daemon: registered from inside the app bundle with
//! SMAppService, so launchd runs it as root straight from
//! `Contents/Resources/resources/vpn` and the person allows it once in System
//! Settings. The GUI reaches it on a root:staff 0660 Unix socket. The route
//! hook is `assets/vpnc-script`, whose `route add` line names the tunnel's
//! utun; the routing socket says when its routes change, and whether the
//! campus route is on it.
//!
//! The bundle belongs to the person, so nothing in it runs as root without a
//! check: the route hook is compiled into this binary and written to a
//! root-owned folder, and a release build verifies openconnect's signature
//! before each start (`prepare`). When an app update replaces this binary it
//! exits once no tunnel depends on it, and launchd starts the new one.

use super::ondemand::StandbyIf;
use super::{log, new_state, parse_args, route_changed, session, Config, State, Tunnel};
use std::ffi::CString;
use std::fs;
use std::io::{Read, Write};
use std::net::Ipv4Addr;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use vpn_protocol::SOCKET_PATH;

const PID_FILE: &str = "/var/run/app.isctcompanion.vpnhelper.pid";
const LOG: &str = "/var/log/app.isctcompanion.vpnhelper.log";
/// The APM's address, which the route hook pins to the physical gateway.
const APM_PIN: &str = "131.112.12.180";
/// A campus address away from the APM's pin, which only the campus route
/// sends through the tunnel.
const CAMPUS_PROBE: Ipv4Addr = Ipv4Addr::new(131, 112, 0, 1);

/// The hook's scoped DNS entry for the campus domains.
const DNS_KEY: &str = "State:/Network/Service/isct-campus-vpn/DNS";

/// The root-owned copy of the route hook. openconnect runs `--script`
/// through `/bin/sh -c` unquoted, so the path must hold no whitespace (an
/// `Application Support` path ran `/Library/Application` and failed with 127).
const ROUTE_HOOK_PATH: &str = "/Library/PrivilegedHelperTools/app.isctcompanion.vpn-script";
const ROUTE_HOOK: &str = include_str!("../assets/vpnc-script");

/// What the osascript installer of helper revisions 1–3 put under /Library.
/// This daemon has its own label, so it can stop that one and remove it.
const LEGACY_LABEL: &str = "app.isctcompanion.vpnhelper";
const LEGACY_FILES: &[&str] = &[
    "/Library/LaunchDaemons/app.isctcompanion.vpnhelper.plist",
    "/Library/PrivilegedHelperTools/app.isctcompanion.vpnhelper",
    "/Library/PrivilegedHelperTools/isct-vpn-script",
];
/// The earlier installer's openconnect copy.
const LEGACY_SUPPORT_DIR: &str = "/Library/Application Support/IsctCompanion";

/// The signer openconnect must carry, set by `bundle-vpn.mjs` when it signs
/// with a Developer ID. A local ad hoc build has none and skips the check.
const SIGNER_TEAM: Option<&str> = option_env!("ISCT_VPN_SIGNER_TEAM");

/// Removes what the hook set up outside the tunnel. It does this itself when
/// openconnect shuts down in order; a daemon restart or a killed openconnect
/// skips it. A pin to an old network's gateway makes the APM unreachable, and
/// resolvers behind a tunnel that is gone make every campus name time out.
fn clear_leftovers() {
    let _ = Command::new("/sbin/route")
        .args(["-n", "delete", "-host", APM_PIN])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if let Ok(mut scutil) = Command::new("/usr/sbin/scutil")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        if let Some(mut input) = scutil.stdin.take() {
            let _ = writeln!(input, "remove {DNS_KEY}");
        }
        let _ = scutil.wait();
    }
}

pub(crate) fn defaults() -> Config {
    bundled(&own_dir())
}

/// The payload beside this binary in the app bundle: openconnect with its
/// libraries as `bundle-vpn.mjs` lays them out.
pub(crate) fn bundled(dir: &Path) -> Config {
    Config {
        socket: SOCKET_PATH.into(),
        openconnect: dir.join("openconnect/bin/openconnect"),
        script: ROUTE_HOOK_PATH.into(),
        server: super::DEFAULT_SERVER.into(),
        libdirs: vec![dir.join("openconnect/lib")],
        log: LOG.into(),
        campus_probe: CAMPUS_PROBE,
    }
}

fn own_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .unwrap_or_default()
}

/// The identity of this binary's file; an update puts another file there.
fn exe_identity() -> Option<(u64, u64)> {
    let meta = fs::metadata(std::env::current_exe().ok()?).ok()?;
    Some((meta.dev(), meta.ino()))
}

/// Stops and removes the earlier osascript install. Each step is allowed to
/// find nothing: a Mac that never had it, or one already cleaned.
fn retire_legacy() {
    let _ = Command::new("/bin/launchctl")
        .args(["bootout", &format!("system/{LEGACY_LABEL}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    for file in LEGACY_FILES {
        let _ = fs::remove_file(file);
    }
    let _ = fs::remove_dir_all(LEGACY_SUPPORT_DIR);
}

/// Writes the route hook root-owned and not writable by anyone else, through
/// a temporary file so openconnect never runs half of it.
fn write_route_hook(path: &Path) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("/"));
    fs::create_dir_all(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o755))?;
    let staged = dir.join(".vpnc-script.new");
    fs::write(&staged, ROUTE_HOOK)?;
    fs::set_permissions(&staged, fs::Permissions::from_mode(0o755))?;
    fs::rename(&staged, path)
}

/// The code requirement openconnect is checked against, for a team.
pub(crate) fn signer_requirement(team: &str) -> String {
    format!(
        "anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] and \
         certificate leaf[field.1.2.840.113635.100.6.1.13] and certificate leaf[subject.OU] = \"{team}\""
    )
}

fn verify_signer(binary: &Path) -> Result<(), String> {
    let Some(team) = SIGNER_TEAM else {
        return Ok(());
    };
    let status = Command::new("/usr/bin/codesign")
        .args(["--verify", "--strict"])
        .arg(format!("-R={}", signer_requirement(team)))
        .arg(binary)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|error| format!("codesign: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "{} is not signed by the app's developer",
            binary.display()
        ))
    }
}

pub(crate) fn main() {
    let cfg = parse_args(std::env::args().skip(1));
    retire_legacy();
    clear_leftovers();
    if let Err(e) = write_route_hook(&cfg.script) {
        log(&cfg, &format!("route hook {}: {e}", cfg.script.display()));
        std::process::exit(1);
    }
    let _ = fs::remove_file(&cfg.socket);
    let listener = match UnixListener::bind(&cfg.socket) {
        Ok(l) => l,
        Err(e) => {
            log(&cfg, &format!("bind {}: {e}", cfg.socket.display()));
            std::process::exit(1);
        }
    };
    let _ = fs::set_permissions(&cfg.socket, fs::Permissions::from_mode(0o660));
    if let Ok(c) = CString::new(cfg.socket.to_string_lossy().as_bytes()) {
        unsafe {
            libc::chown(c.as_ptr(), 0, 20); // root:staff
        }
    }
    log(&cfg, "helper started");
    let state = new_state();
    let (watching_cfg, watching_state) = (cfg.clone(), state.clone());
    let watched = watch_routes(Box::new(move |index| {
        route_changed(&watching_cfg, &watching_state, Some(index));
    }));
    if let Err(error) = watched {
        log(&cfg, &format!("watch routes: {error}"));
        std::process::exit(1);
    }
    let served = listener.set_nonblocking(true).and_then(|()| {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        runtime.block_on(serve(listener, cfg.clone(), state))
    });
    if let Err(error) = served {
        log(&cfg, &format!("serve: {error}"));
        std::process::exit(1);
    }
}

/// One session per connection, until the process ends.
async fn serve(listener: UnixListener, cfg: Config, state: State) -> std::io::Result<()> {
    let listener = tokio::net::UnixListener::from_std(listener)?;
    let started_as = exe_identity();
    loop {
        let stream = match listener.accept().await {
            Ok((stream, _)) => stream,
            Err(error) => {
                log(&cfg, &format!("accept: {error}"));
                continue;
            }
        };
        hand_over_if_replaced(&cfg, &state, started_as);
        let (cfg, state) = (cfg.clone(), state.clone());
        tokio::spawn(async move {
            let (reader, writer) = stream.into_split();
            session::serve(cfg.clone(), state.clone(), reader, writer).await;
            hand_over_if_replaced(&cfg, &state, started_as);
        });
    }
}

/// An update replaced this binary: hand over to the new one once no tunnel
/// depends on this process. A session open now sees its connection close
/// and opens a new one to the new helper.
fn hand_over_if_replaced(cfg: &Config, state: &State, started_as: Option<(u64, u64)>) {
    if exe_identity() != started_as && state.lock().tunnel.is_none() {
        log(cfg, "helper replaced; exiting for launchd to start it");
        std::process::exit(0);
    }
}

pub(crate) fn decode_output(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

pub(crate) fn prepare(cmd: &mut Command, cfg: &Config) -> Result<(), String> {
    verify_signer(&cfg.openconnect)?;
    cmd.arg("--pid-file").arg(PID_FILE);
    if !cfg.libdirs.is_empty() {
        let joined = cfg
            .libdirs
            .iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect::<Vec<_>>()
            .join(":");
        cmd.env("DYLD_LIBRARY_PATH", joined);
    }
    Ok(())
}

/// launchd owns the daemon's lifetime; openconnect needs no extra tie to it.
pub(crate) fn adopt(_child: &Child, _cfg: &Config) {}

/// Whether the campus route goes through the tunnel's utun, which the route
/// hook's `route add` line named.
pub(crate) fn campus_routed(tunnel: &Tunnel, cfg: &Config) -> bool {
    let own = tunnel_index(tunnel);
    own.is_some() && route_interface(cfg.campus_probe) == own
}

/// The index of the interface the system sends `address` out of now, as a
/// routing socket's `RTM_GET` answers.
fn route_interface(address: Ipv4Addr) -> Option<u32> {
    use std::os::fd::FromRawFd;
    use std::sync::atomic::{AtomicI32, Ordering};
    static SEQUENCE: AtomicI32 = AtomicI32::new(0);
    // The kernel's layout: the header, then each address the flags name, in
    // flag order. Both addresses are a multiple of four bytes long.
    #[repr(C)]
    struct Get {
        header: libc::rt_msghdr,
        destination: libc::sockaddr_in,
        interface: libc::sockaddr_dl,
    }
    let fd = unsafe { libc::socket(libc::PF_ROUTE, libc::SOCK_RAW, libc::AF_INET) };
    if fd < 0 {
        return None;
    }
    let mut socket = unsafe { fs::File::from_raw_fd(fd) };
    // Every route change reaches this socket too; an answer that never comes
    // must not hold the caller.
    let timeout = libc::timeval {
        tv_sec: 1,
        tv_usec: 0,
    };
    unsafe {
        libc::setsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_RCVTIMEO,
            (&timeout as *const libc::timeval).cast(),
            std::mem::size_of::<libc::timeval>() as libc::socklen_t,
        );
    }
    let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let mut get: Get = unsafe { std::mem::zeroed() };
    get.header.rtm_msglen = std::mem::size_of::<Get>() as u16;
    get.header.rtm_version = libc::RTM_VERSION as u8;
    get.header.rtm_type = libc::RTM_GET as u8;
    get.header.rtm_addrs = libc::RTA_DST | libc::RTA_IFP;
    get.header.rtm_seq = sequence;
    get.destination.sin_len = std::mem::size_of::<libc::sockaddr_in>() as u8;
    get.destination.sin_family = libc::AF_INET as u8;
    get.destination.sin_addr.s_addr = u32::from(address).to_be();
    get.interface.sdl_len = std::mem::size_of::<libc::sockaddr_dl>() as u8;
    get.interface.sdl_family = libc::AF_LINK as u8;
    let bytes = unsafe {
        std::slice::from_raw_parts(
            (&get as *const Get).cast::<u8>(),
            std::mem::size_of::<Get>(),
        )
    };
    socket.write_all(bytes).ok()?;
    let pid = unsafe { libc::getpid() };
    let mut message = [0u8; 2048];
    loop {
        let read = socket.read(&mut message).ok()?;
        if read < std::mem::size_of::<libc::rt_msghdr>() {
            continue;
        }
        let answer: libc::rt_msghdr = unsafe { std::ptr::read_unaligned(message.as_ptr().cast()) };
        if answer.rtm_pid == pid && answer.rtm_seq == sequence {
            return (answer.rtm_errno == 0 && answer.rtm_index != 0)
                .then_some(u32::from(answer.rtm_index));
        }
    }
}

/// Calls `changed` with the interface index of every route added, changed
/// or removed, and of every interface change, for the life of the process.
/// Each read of a routing socket is one message, which starts with its
/// header.
fn watch_routes(changed: Box<dyn Fn(u32) + Send>) -> std::io::Result<()> {
    use std::os::fd::FromRawFd;
    let fd = unsafe { libc::socket(libc::PF_ROUTE, libc::SOCK_RAW, libc::AF_UNSPEC) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    let mut socket = unsafe { fs::File::from_raw_fd(fd) };
    std::thread::spawn(move || {
        let mut message = [0u8; 2048];
        loop {
            let read = match socket.read(&mut message) {
                Ok(read) => read,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            };
            if read < std::mem::size_of::<libc::rt_msghdr>() {
                continue;
            }
            let header: libc::rt_msghdr =
                unsafe { std::ptr::read_unaligned(message.as_ptr().cast()) };
            match i32::from(header.rtm_type) {
                libc::RTM_ADD | libc::RTM_DELETE | libc::RTM_CHANGE => {
                    changed(u32::from(header.rtm_index));
                }
                libc::RTM_IFINFO => {
                    let header: libc::if_msghdr =
                        unsafe { std::ptr::read_unaligned(message.as_ptr().cast()) };
                    changed(u32::from(header.ifm_index));
                }
                _ => {}
            }
        }
    });
    Ok(())
}

/// openconnect is not reaped while its tunnel is held (`await_exit`), so
/// `pid` is still it.
pub(crate) fn terminate(pid: u32, _cfg: &Config) {
    unsafe {
        libc::kill(pid as i32, libc::SIGTERM);
    }
}

pub(crate) fn kill(pid: u32) {
    unsafe {
        libc::kill(pid as i32, libc::SIGKILL);
    }
}

/// Returns once `child` has exited, leaving it to be reaped.
pub(crate) fn await_exit(child: &Child) {
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    while unsafe {
        libc::waitid(
            libc::P_PID,
            child.id(),
            &mut info,
            libc::WEXITED | libc::WNOWAIT,
        )
    } < 0
        && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted
    {}
}

pub(crate) fn after_stop(_cfg: &Config) {
    let _ = fs::remove_file(PID_FILE);
    clear_leftovers();
}

/// The tunnel's utun, named by the route hook's `route add` line.
pub(crate) fn tunnel_index(tunnel: &Tunnel) -> Option<u32> {
    let name = CString::new(tunnel.ifname.as_deref()?).ok()?;
    let index = unsafe { libc::if_nametoindex(name.as_ptr()) };
    (index != 0).then_some(index)
}

/// A utun of the helper's own for standby. With `packet_information` on,
/// tun strips the 4-byte header macOS puts on every utun packet and adds it
/// back on writes, so ipstack sees bare IP. tun sets the address and the mask
/// one call at a time, and macOS then keeps a /24; `ifconfig` sets the /32
/// point-to-point address in one, as the route hook does for the tunnel. The
/// helper installs every route.
pub(crate) fn standby_device(_cfg: &Config) -> Result<tun::AsyncDevice, String> {
    use super::ondemand::{STANDBY_ADDRESS, STANDBY_MTU};
    use tun::AbstractDevice;
    let mut config = tun::Configuration::default();
    config.mtu(STANDBY_MTU).up();
    config.platform_config(|platform| {
        platform.packet_information(true).enable_routing(false);
    });
    let device = tun::create_as_async(&config).map_err(|error| error.to_string())?;
    let name = device.tun_name().map_err(|error| error.to_string())?;
    let address = STANDBY_ADDRESS.to_string();
    let output = Command::new("/sbin/ifconfig")
        .args([
            &name,
            "inet",
            &address,
            &address,
            "netmask",
            "255.255.255.255",
            "up",
        ])
        .stdin(Stdio::null())
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    Ok(device)
}

pub(crate) fn standby_interface(device: &tun::AsyncDevice) -> Result<StandbyIf, String> {
    use tun::AbstractDevice;
    let name = device.tun_name().map_err(|error| error.to_string())?;
    Ok(StandbyIf { name })
}

fn route(action: &str, net: Ipv4Addr, len: u8, interface: &StandbyIf) -> Result<(), String> {
    run_route(&[
        "-n",
        action,
        "-net",
        &format!("{net}/{len}"),
        "-interface",
        &interface.name,
    ])
}

/// The tunnel's routes point at its utun by name.
pub(crate) type Via = String;

pub(crate) fn tunnel_via(tunnel: &Tunnel) -> Option<Via> {
    tunnel.ifname.clone()
}

/// A publisher's address through the tunnel.
pub(crate) fn add_host_route(ip: Ipv4Addr, via: &Via) -> Result<(), String> {
    run_route(&["-n", "add", "-host", &ip.to_string(), "-interface", via])
}

pub(crate) fn delete_host_route(ip: Ipv4Addr, via: &Via) -> Result<(), String> {
    run_route(&["-n", "delete", "-host", &ip.to_string(), "-interface", via])
}

/// A publisher's IPv6 address refused at once (`-reject` answers
/// unreachable), so a browser falls back to its IPv4 one, which goes through
/// the tunnel.
pub(crate) fn add_refused_route(ip: std::net::Ipv6Addr) -> Result<(), String> {
    run_route(&[
        "-n",
        "add",
        "-inet6",
        "-host",
        &ip.to_string(),
        "::1",
        "-reject",
    ])
}

pub(crate) fn delete_refused_route(ip: std::net::Ipv6Addr) -> Result<(), String> {
    run_route(&["-n", "delete", "-inet6", "-host", &ip.to_string()])
}

fn run_route(args: &[&str]) -> Result<(), String> {
    let output = Command::new("/sbin/route")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        return Ok(());
    }
    Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
}

pub(crate) fn add_standby_route(
    net: Ipv4Addr,
    len: u8,
    interface: &StandbyIf,
) -> Result<(), String> {
    route("add", net, len, interface)
}

pub(crate) fn delete_standby_route(
    net: Ipv4Addr,
    len: u8,
    interface: &StandbyIf,
) -> Result<(), String> {
    route("delete", net, len, interface)
}

/// `IP_BOUND_IF`: the socket's packets leave through `index` only.
pub(crate) fn bind_to_interface(socket: &socket2::Socket, index: u32) -> std::io::Result<()> {
    socket.bind_device_by_index_v4(std::num::NonZeroU32::new(index))
}

/// Whether an established TCP connection has `address`, the tunnel's own,
/// as its local end: one going through the tunnel, such as an open SSH.
pub(crate) fn has_connections(address: Ipv4Addr) -> bool {
    let Ok(out) = Command::new("/usr/sbin/netstat")
        .args(["-an", "-p", "tcp", "-f", "inet"])
        .output()
    else {
        return false;
    };
    established_from(&String::from_utf8_lossy(&out.stdout), address)
}

/// `netstat -an` lines name the local end as `a.b.c.d.port`.
pub(crate) fn established_from(table: &str, address: Ipv4Addr) -> bool {
    table.lines().any(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        fields.len() >= 6
            && fields[5] == "ESTABLISHED"
            && fields[3]
                .rsplit_once('.')
                .and_then(|(host, _)| host.parse::<Ipv4Addr>().ok())
                == Some(address)
    })
}

/// Bytes in and out of interface `index` so far, from its link counters.
/// They wrap at 2^32 per direction; only a change is read from them.
pub(crate) fn traffic(index: u32) -> Option<u64> {
    let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
    if unsafe { libc::getifaddrs(&mut list) } != 0 {
        return None;
    }
    let mut found = None;
    let mut entry = list;
    while !entry.is_null() {
        let ifa = unsafe { &*entry };
        entry = ifa.ifa_next;
        if ifa.ifa_addr.is_null()
            || ifa.ifa_data.is_null()
            || i32::from(unsafe { (*ifa.ifa_addr).sa_family }) != libc::AF_LINK
            || unsafe { libc::if_nametoindex(ifa.ifa_name) } != index
        {
            continue;
        }
        let data = unsafe { &*(ifa.ifa_data as *const libc::if_data) };
        found = Some(u64::from(data.ifi_ibytes) + u64::from(data.ifi_obytes));
        break;
    }
    unsafe { libc::freeifaddrs(list) };
    found
}
