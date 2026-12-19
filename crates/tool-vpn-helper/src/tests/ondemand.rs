use super::*;

/// Standby must cover every campus address except the bypassed ones: a
/// bypassed sign-in host caught by standby would wait on the very tunnel its
/// sign-in is meant to start, and a gap would send campus traffic past it.
#[test]
fn standby_routes_cover_campus_except_the_bypass() {
    let apm = Ipv4Addr::new(131, 112, 12, 180);
    let portal = Ipv4Addr::new(131, 112, 12, 30);
    let outside = Ipv4Addr::new(18, 180, 118, 233);
    let prefixes = standby_prefixes(&[apm, portal, outside, apm]);
    let covers = |host: Ipv4Addr| {
        prefixes
            .iter()
            .filter(|(net, len)| {
                let mask = u32::MAX << (32 - u32::from(*len));
                u32::from(host) & mask == u32::from(*net)
            })
            .count()
    };
    assert_eq!(covers(apm), 0);
    assert_eq!(covers(portal), 0);
    for host in [
        Ipv4Addr::new(131, 112, 0, 0),
        Ipv4Addr::new(131, 112, 12, 181),
        Ipv4Addr::new(131, 112, 12, 31),
        Ipv4Addr::new(131, 112, 23, 78),
        Ipv4Addr::new(131, 112, 255, 255),
    ] {
        assert_eq!(covers(host), 1, "{host}");
    }
    let size: u64 = prefixes.iter().map(|(_, len)| 1u64 << (32 - len)).sum();
    assert_eq!(size, (1 << 16) - 2);
    // Nothing to bypass is the whole campus in one route.
    assert_eq!(standby_prefixes(&[outside]), vec![CAMPUS]);
}

const MINUTE: Duration = Duration::from_secs(60);

/// Feeds `idleness` a reading every 15 seconds for `minutes`, carrying
/// `per_minute` bytes; the minute it ended, if it did.
fn run(
    idleness: &mut Idleness,
    start: Instant,
    pid: u32,
    minutes: u64,
    per_minute: u64,
) -> Option<u64> {
    let mut bytes = 0;
    for tick in 0..=minutes * 4 {
        if idleness.observe(
            start + IDLE_CHECK * tick as u32,
            Some(Reading { pid, bytes }),
        ) {
            return Some(tick / 4);
        }
        bytes += per_minute / 4;
    }
    None
}

/// The school's ports are few: a tunnel nobody uses ends after 15 minutes,
/// and keepalives alone (an SSH sitting at its prompt) do not count as use.
#[test]
fn a_tunnel_ends_after_15_minutes_without_real_traffic() {
    let start = Instant::now();
    assert_eq!(run(&mut Idleness::default(), start, 1, 60, 0), Some(15));
    // ServerAliveInterval keepalives only.
    assert_eq!(run(&mut Idleness::default(), start, 1, 60, 200), Some(15));

    // Real use keeps it, and the 15 minutes count from the last use.
    let mut idleness = Idleness::default();
    assert_eq!(run(&mut idleness, start, 1, 120, 40 * 1024), None);
    assert_eq!(run(&mut idleness, start + 121 * MINUTE, 1, 60, 0), Some(15));

    // A new tunnel is watched afresh, and no tunnel ends nothing.
    let mut idleness = Idleness::default();
    assert_eq!(run(&mut idleness, start, 1, 10, 0), None);
    assert_eq!(run(&mut idleness, start + 10 * MINUTE, 2, 60, 0), Some(15));
    assert!(!idleness.observe(start, None));
}
