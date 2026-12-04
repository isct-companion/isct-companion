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
