use super::*;
#[cfg(unix)]
use tokio::sync::mpsc;

/// The daemon acts only on these openconnect lines. A change in wording
/// upstream must show up here, not as a silently never-connected tunnel.
#[test]
fn only_the_address_device_and_campus_route_lines_are_acted_on() {
    assert_eq!(
        observe("Configured as 10.1.2.3, with SSL connected"),
        Observation::Address("10.1.2.3".into())
    );
    assert_eq!(
        observe("add net 131.112.0.0: gateway utun7"),
        Observation::Route("utun7".into())
    );
    // The default route and any other subnet never mark the tunnel as up.
    assert_eq!(
        observe("add net 0.0.0.0: gateway utun7"),
        Observation::Other
    );
    assert_eq!(observe("add net 131.112.0.0: gateway"), Observation::Other);
    // On Windows the route is read from the table on the adapter named here.
    assert_eq!(
        observe("Using Wintun device 'isct-campus', index 23"),
        Observation::Device {
            name: "isct-campus".into(),
            index: 23
        }
    );
    assert_eq!(
        observe("Using Wintun device 'isct-campus', index none"),
        Observation::Other
    );
}

/// A line in the system code page (here GBK, as on a Chinese Windows) once
/// stopped the reader, so the Wintun line after it and the failure's reason
/// never arrived.
#[test]
fn a_line_that_is_not_utf8_does_not_end_the_reading() {
    let output: &[u8] = b"Set up UDP failed\r\n\xD6\xD0\xCE\xC4 error\nUsing Wintun device 'isct-campus', index 49\n";
    let mut lines = Vec::new();
    each_line(output, |line| lines.push(line.to_string()));
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0], "Set up UDP failed");
    assert!(lines[1].ends_with(" error"));
    assert_eq!(
        observe(&lines[2]),
        Observation::Device {
            name: "isct-campus".into(),
            index: 49
        }
    );
}

/// The session end openconnect prints is what the countdown and the ending
/// reminder rest on; the helper runs it with TZ=UTC so the zone is fixed.
#[test]
fn the_session_end_is_read_from_openconnects_utc_line() {
    // 2026-11-03 08:55:07 UTC, the 17:55:07 JST a real session reported.
    assert_eq!(
        observe("Session authentication will expire at Tue, 03 Nov 2026 08:55:07 UTC"),
        Observation::Expires(1_793_696_107)
    );
    assert_eq!(utc_seconds("Thu, 01 Jan 1970 00:00:00 UTC"), Some(0));
    assert_eq!(
        utc_seconds("Thu, 29 Feb 2024 23:59:59 UTC"),
        Some(1_709_251_199)
    );
    // Another zone is not guessed at.
    assert_eq!(
        observe("Session authentication will expire at Tue, 03 Nov 2026 17:55:07 JST"),
        Observation::Other
    );
}

/// A stand-in openconnect: a shell script with `body`, run as the helper
/// runs openconnect.
#[cfg(unix)]
fn stand_in(name: &str, body: &str) -> Config {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("isct-tunnel-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let openconnect = dir.join("openconnect");
    std::fs::write(&openconnect, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&openconnect, std::fs::Permissions::from_mode(0o755)).unwrap();
    Config {
        socket: dir.join("socket"),
        openconnect,
        script: "/usr/bin/true".into(),
        server: "apm.invalid".into(),
        libdirs: Vec::new(),
        log: dir.join("log"),
        // The stand-in's tunnel is the loopback interface, which really
        // carries this address.
        campus_probe: std::net::Ipv4Addr::LOCALHOST,
    }
}

/// Starts the stand-in and returns the tunnel states the sessions are told,
/// up to the first one that is down.
#[cfg(unix)]
fn run_tunnel(cfg: &Config, then: impl FnOnce(&State)) -> Vec<Report> {
    let state = new_state();
    let (events, mut told) = mpsc::unbounded_channel();
    state.lock().sessions.push((1, events));
    let cookie = SessionCookie::new("MRHSession=a").unwrap();
    let limits = IdleLimits {
        quiet_secs: 300,
        unused_secs: 1800,
        use_bytes: 2048,
        use_window_secs: 60,
    };
    start(cfg, &state, &cookie, limits);
    let mut seen = Vec::new();
    let mut then = Some(then);
    while let Some(Event::Tunnel { tunnel }) = told.blocking_recv() {
        let up = matches!(tunnel, Report::Up { .. });
        let down = matches!(tunnel, Report::Down { .. });
        seen.push(tunnel);
        if down {
            break;
        }
        if up {
            if let Some(then) = then.take() {
                then(&state);
            }
        }
    }
    seen
}

/// The app hears about the tunnel only when it changes: connecting, up with
/// its address and session end once the campus route is on it, and down
/// with why. A tunnel whose openconnect ended by itself (its session, or a
/// network change) is reported ended rather than left connected; one that
/// never came up failed; one the app stopped is stopped.
#[cfg(unix)]
#[test]
fn a_tunnel_is_reported_as_it_comes_up_and_as_its_openconnect_ends() {
    let up_lines = "echo 'Configured as 10.1.2.3, with SSL connected'\n\
                    echo 'add net 131.112.0.0: gateway lo0'";
    let up = |expires| Report::Up {
        address: "10.1.2.3".into(),
        expires,
    };
    let ended = stand_in(
        "ended",
        &format!(
            "{up_lines}\n\
             echo 'Session authentication will expire at Tue, 03 Nov 2026 08:55:07 UTC'"
        ),
    );
    assert_eq!(
        run_tunnel(&ended, |_| {}),
        [
            Report::Connecting,
            up(None),
            up(Some(1_793_696_107)),
            Report::Down {
                end: Some(End::Exited)
            }
        ]
    );

    let failed = stand_in("failed", "echo 'Configured as 10.1.2.3'\nexit 3");
    let seen = run_tunnel(&failed, |_| {});
    assert!(
        matches!(
            seen.as_slice(),
            [Report::Connecting, Report::Down { end: Some(End::Failed { detail }) }]
                if detail.contains("openconnect exited")
        ),
        "{seen:?}"
    );

    let stopped = stand_in("stopped", &format!("{up_lines}\nexec sleep 30"));
    let stopping = stopped.clone();
    assert_eq!(
        run_tunnel(&stopped, move |state| stop(&stopping, state, End::Stopped)),
        [
            Report::Connecting,
            up(None),
            Report::Down {
                end: Some(End::Stopped)
            }
        ]
    );
}

/// The route hook run for real over stub `route`, `netstat`, `scutil`,
/// `ifconfig` and `logger`, which record their calls; the routes are the ones
/// a Mac had on a phone hotspot behind a Tailscale exit node.
#[cfg(unix)]
fn hook(reason: &str, name: &str) -> String {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("isct-hook-{}-{name}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let calls = dir.join("calls");
    fs::write(&calls, "").unwrap();
    for tool in ["route", "scutil", "ifconfig", "logger"] {
        // Only scutil is fed its commands on stdin.
        let input = if tool == "scutil" { "cat" } else { "true" };
        let stub = dir.join(tool);
        fs::write(
            &stub,
            format!(
                "#!/bin/sh\n{{ echo \"{tool} $*\"; {input}; }} >> '{}'\n",
                calls.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&stub, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let netstat = dir.join("netstat");
    fs::write(
        &netstat,
        "#!/bin/sh\ncat <<'ROUTES'\nDestination Gateway Flags Netif\n\
         default link#48 UCSg utun14\n\
         default 172.20.10.1 UGScIg en0\n\
         default link#33 UCSIg bridge100 !\n\
         ROUTES\n",
    )
    .unwrap();
    fs::set_permissions(&netstat, fs::Permissions::from_mode(0o755)).unwrap();
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/vpnc-script");
    let status = Command::new("/bin/sh")
        .arg(script)
        .env("PATH", format!("{}:/usr/bin:/bin", dir.display()))
        .env("reason", reason)
        .env("TUNDEV", "utun13")
        .env("INTERNAL_IP4_ADDRESS", "131.112.9.9")
        .stdin(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success());
    let recorded = fs::read_to_string(&calls).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    recorded
}

/// A network change must re-pin the APM to the gateway of the network the Mac
/// is on now, past a Tailscale default route, or openconnect can never reach
/// it again; and the campus resolvers go until the tunnel is back, or campus
/// names, the APM's included, time out for a new sign-in too.
#[cfg(unix)]
#[test]
fn a_reconnect_attempt_repins_the_apm_and_withdraws_the_campus_resolvers() {
    let calls = hook("attempt-reconnect", "attempt");
    assert!(
        calls.contains("route delete -host 131.112.12.180"),
        "{calls}"
    );
    assert!(
        calls.contains("route add -host 131.112.12.180 172.20.10.1"),
        "{calls}"
    );
    assert!(
        calls.contains("remove State:/Network/Service/isct-campus-vpn/DNS"),
        "{calls}"
    );
    assert!(
        !calls.contains("-net 131.112.0.0/16"),
        "the tunnel's route stays: {calls}"
    );
    assert!(hook("reconnect", "back").contains("d.add ServerAddresses"));
}

/// Nothing outside the tunnel outlives it.
#[cfg(unix)]
#[test]
fn a_disconnect_removes_the_pin_the_route_and_the_resolvers() {
    let calls = hook("disconnect", "down");
    assert!(
        calls.contains("route delete -net 131.112.0.0/16"),
        "{calls}"
    );
    assert!(
        calls.contains("route delete -host 131.112.12.180"),
        "{calls}"
    );
    assert!(calls.contains("remove State:/Network"), "{calls}");
}

/// The daemon runs as root from inside the app bundle: it must start the
/// openconnect beside it, never a Homebrew one, and the route hook it hands
/// openconnect must be the root-owned copy, not the bundle's, which the
/// person can edit, at a path the shell does not split.
#[cfg(target_os = "macos")]
#[test]
fn the_bundled_daemon_runs_its_own_openconnect_and_a_root_owned_hook() {
    let dir =
        std::path::Path::new("/Applications/Isct Companion.app/Contents/Resources/resources/vpn");
    let cfg = platform::bundled(dir);
    assert_eq!(cfg.openconnect, dir.join("openconnect/bin/openconnect"));
    assert_eq!(cfg.libdirs, vec![dir.join("openconnect/lib")]);
    assert!(cfg.script.starts_with("/Library/PrivilegedHelperTools"));
    // openconnect hands the path to /bin/sh unquoted.
    assert!(!cfg.script.to_string_lossy().contains(char::is_whitespace));
}

/// launchd must be able to parse the daemon's plist, run the helper where
/// `bundle-vpn.mjs` puts it, and not as background work: its idle check then
/// woke minutes late and an unused tunnel stayed up past the school's limit.
#[cfg(target_os = "macos")]
#[test]
fn the_daemon_plist_runs_the_bundled_helper_interactively() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/assets/app.isctcompanion.vpn.plist"
    );
    let lint = Command::new("/usr/bin/plutil")
        .arg("-lint")
        .arg(path)
        .output()
        .unwrap();
    assert!(
        lint.status.success(),
        "{}",
        String::from_utf8_lossy(&lint.stdout)
    );
    let plist = std::fs::read_to_string(path).unwrap();
    assert!(plist.contains("<string>Contents/Resources/resources/vpn/isct-vpn-helper</string>"));
    assert!(plist.contains("<key>ProcessType</key>\n  <string>Interactive</string>"));
    assert!(!plist.contains("/opt/homebrew"));
}

/// A requirement with a typo would refuse every start; `csreq` compiles it the
/// way `codesign -R` does.
#[cfg(target_os = "macos")]
#[test]
fn the_signer_requirement_compiles() {
    let out = std::env::temp_dir().join(format!("isct-req-{}", std::process::id()));
    let status = Command::new("/usr/bin/csreq")
        .arg(format!("-r={}", platform::signer_requirement("FB7AL944GK")))
        .arg("-b")
        .arg(&out)
        .status()
        .unwrap();
    let _ = std::fs::remove_file(&out);
    assert!(status.success());
}
