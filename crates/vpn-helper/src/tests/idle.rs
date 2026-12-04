use super::*;

/// The limits the app hands over with a first start.
const LIMITS: IdleLimits = IdleLimits {
    quiet_secs: 5 * 60,
    unused_secs: 30 * 60,
    use_bytes: 2 * 1024,
    use_window_secs: 60,
};

/// Feeds a fresh `Idleness` a reading every `SAMPLE` for `minutes`, carrying
/// `per_minute` bytes and `open` connections; the minute it ended, if it did.
fn run(minutes: u64, per_minute: u64, open: bool) -> Option<(u64, End)> {
    let start = Instant::now();
    let mut idleness = Idleness::new(LIMITS, start);
    let per_sample = per_minute * SAMPLE.as_secs() / 60;
    let mut bytes = 0;
    for sample in 0..=minutes * 60 / SAMPLE.as_secs() {
        let now = start + SAMPLE * sample as u32;
        if let Some(end) = idleness.observe(now, bytes, open) {
            return Some((now.duration_since(start).as_secs() / 60, end));
        }
        bytes += per_sample;
    }
    None
}

/// The school's ports are few: a tunnel nobody uses ends after the quiet
/// time, an open connection (an SSH sitting at its prompt) keeps it, and
/// keepalives alone do not keep one past the unused time.
#[test]
fn a_tunnel_ends_when_unused_and_open_connections_keep_it_until_the_unused_limit() {
    assert_eq!(run(60, 0, false), Some((5, End::Idle)));
    // An SSH at its prompt with ServerAliveInterval: keepalives only.
    assert_eq!(run(60, 200, true), Some((30, End::Unused)));
    // Real use keeps any tunnel, connections or not.
    assert_eq!(run(120, 40 * 1024, false), None);
}

/// Only an established connection from the tunnel's own address counts: the
/// app's sign-in and refreshes leave from the physical interface.
#[cfg(target_os = "macos")]
#[test]
fn netstat_counts_established_connections_from_the_tunnel_address() {
    let tunnel = std::net::Ipv4Addr::new(10, 7, 0, 12);
    let table = "\
Active Internet connections (including servers)
Proto Recv-Q Send-Q  Local Address          Foreign Address        (state)
tcp4       0      0  192.168.1.20.56308     131.112.12.180.443     ESTABLISHED
tcp4       0      0  10.7.0.12.52011        131.112.125.5.22       TIME_WAIT
tcp4       0      0  10.7.0.120.52012       131.112.125.5.22       ESTABLISHED
";
    assert!(!platform::established_from(table, tunnel));
    let open = format!(
        "{table}tcp4       0      0  10.7.0.12.52013        131.112.125.5.22       ESTABLISHED\n"
    );
    assert!(platform::established_from(&open, tunnel));
}
