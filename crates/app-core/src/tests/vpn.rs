use super::*;
use std::collections::{HashMap, VecDeque};

/// What Core asked of the helper.
#[derive(Clone, Debug, PartialEq)]
enum Call {
    Open,
    Start(IdleLimits),
    Stop,
    Hold(Vec<Ipv4Addr>),
    Release,
    Routes(Vec<Ipv4Addr>, Vec<Ipv6Addr>),
}

/// The helper as scripted: every call is recorded, and an open, start or
/// stop is answered at once with the next queued facts, told at the test's
/// time. A call with none queued fails the test.
#[derive(Default)]
struct FakeHelper {
    service: OnceLock<Weak<VpnService>>,
    now: Mutex<Option<DateTime<Utc>>>,
    calls: Mutex<Vec<Call>>,
    answers: Mutex<VecDeque<Vec<HelperFact>>>,
    names: Mutex<HashMap<String, Vec<IpAddr>>>,
    /// Runs inside the next lookup, as the person may act while one blocks.
    while_resolving: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl FakeHelper {
    fn answer(&self, facts: impl IntoIterator<Item = HelperFact>) {
        self.answers
            .lock()
            .unwrap()
            .push_back(facts.into_iter().collect());
    }

    fn at(&self, now: DateTime<Utc>) {
        *self.now.lock().unwrap() = Some(now);
    }

    /// Facts the helper reports by itself.
    fn tell(&self, facts: impl IntoIterator<Item = HelperFact>) {
        let service = self.service.get().unwrap().upgrade().unwrap();
        let now = self.now.lock().unwrap().unwrap_or_else(|| at(T0));
        for fact in facts {
            service.observe(fact, now);
        }
    }

    fn called(&self, call: Call) {
        let answers = matches!(call, Call::Open | Call::Start(_) | Call::Stop);
        self.calls.lock().unwrap().push(call);
        if answers {
            let facts = self
                .answers
                .lock()
                .unwrap()
                .pop_front()
                .expect("unscripted helper call");
            self.tell(facts);
        }
    }

    fn calls(&self) -> Vec<Call> {
        std::mem::take(&mut *self.calls.lock().unwrap())
    }
}

impl VpnPort for FakeHelper {
    fn open(&self, _facts: Arc<dyn Fn(HelperFact) + Send + Sync>) {
        self.called(Call::Open);
    }
    fn start_tunnel(&self, _cookie: &SessionCookie, idle: IdleLimits) -> Result<(), VpnError> {
        self.called(Call::Start(idle));
        Ok(())
    }
    fn stop_tunnel(&self) -> Result<(), VpnError> {
        self.called(Call::Stop);
        Ok(())
    }
    fn hold_standby(&self, bypass: &[Ipv4Addr]) -> Result<(), VpnError> {
        self.called(Call::Hold(bypass.to_vec()));
        Ok(())
    }
    fn release_standby(&self) -> Result<(), VpnError> {
        self.called(Call::Release);
        Ok(())
    }
    fn route_publishers(&self, v4: &[Ipv4Addr], v6: &[Ipv6Addr]) -> Result<(), VpnError> {
        self.called(Call::Routes(v4.to_vec(), v6.to_vec()));
        Ok(())
    }
    fn resolve(&self, name: &str) -> Vec<IpAddr> {
        let meanwhile = self.while_resolving.lock().unwrap().take();
        if let Some(meanwhile) = meanwhile {
            meanwhile();
        }
        self.names
            .lock()
            .unwrap()
            .get(name)
            .cloned()
            .unwrap_or_default()
    }
    fn close(&self) {
        self.tell([HelperFact::Lost(VpnError::Timeout)]);
    }
}

/// What the shell heard.
#[derive(Default)]
struct Heard {
    notices: Mutex<Vec<VpnNotice>>,
    sign_ins: Mutex<Vec<LoginGuard>>,
    tunnels_up: AtomicBool,
}

impl VpnListener for Heard {
    fn changed(&self, _state: VpnState, notice: Option<VpnNotice>) {
        self.notices.lock().unwrap().extend(notice);
    }
    fn sign_in(&self, login: LoginGuard) {
        self.sign_ins.lock().unwrap().push(login);
    }
}

impl Heard {
    fn notices(&self) -> Vec<VpnNotice> {
        std::mem::take(&mut *self.notices.lock().unwrap())
    }
}

struct Rig {
    helper: Arc<FakeHelper>,
    service: Arc<VpnService>,
    heard: Arc<Heard>,
}

/// A service over the fake helper, its link opened onto `tunnel`.
fn rig_with(own_helper: Option<PathBuf>, tunnel: TunnelFact) -> Rig {
    let helper = Arc::new(FakeHelper::default());
    let service = VpnService::new(helper.clone(), own_helper);
    helper.service.set(Arc::downgrade(&service)).unwrap();
    let heard = Arc::new(Heard::default());
    let up = heard.clone();
    service.attach(
        heard.clone(),
        VpnHooks {
            duties_changed: Box::new(|| {}),
            tunnel_up: Box::new(move || up.tunnels_up.store(true, Ordering::SeqCst)),
        },
    );
    helper.answer([attached(None, tunnel)]);
    service.refresh();
    helper.calls();
    Rig {
        helper,
        service,
        heard,
    }
}

fn rig() -> Rig {
    rig_with(None, TunnelFact::Down(None))
}

fn attached(program: Option<&str>, tunnel: TunnelFact) -> HelperFact {
    HelperFact::Attached {
        program: program.map(PathBuf::from),
        tunnel,
    }
}

fn up(expires_at: Option<DateTime<Utc>>) -> TunnelFact {
    TunnelFact::Up {
        address: "10.1.2.3".into(),
        expires_at,
    }
}

fn down(end: TunnelEnd) -> HelperFact {
    HelperFact::Tunnel(TunnelFact::Down(Some(end)))
}

fn connected(expires_at: Option<DateTime<Utc>>) -> VpnState {
    VpnState::Connected { expires_at }
}

fn cookie() -> SessionCookie {
    SessionCookie::new("MRHSession=abc; F5_ST=def").unwrap()
}

const T0: i64 = 1_793_690_000;

fn at(seconds: i64) -> DateTime<Utc> {
    use chrono::TimeZone;
    Utc.timestamp_opt(seconds, 0).single().unwrap()
}

fn minutes_after(start: DateTime<Utc>, minutes: i64) -> DateTime<Utc> {
    start + Duration::minutes(minutes)
}

impl Rig {
    /// A tunnel the person starts at `now`, which the helper brings up.
    fn press_up(&self, now: DateTime<Utc>) -> VpnState {
        self.helper.at(now);
        self.helper.answer([
            HelperFact::Tunnel(TunnelFact::Connecting),
            HelperFact::Tunnel(up(None)),
        ]);
        let login = self.service.press().unwrap();
        self.service.signed_in_at(login, Ok(cookie()), now)
    }

    fn quiet_minutes_of_last_start(&self) -> u64 {
        self.helper
            .calls()
            .into_iter()
            .rev()
            .find_map(|call| match call {
                Call::Start(idle) => Some(idle.quiet_secs / 60),
                _ => None,
            })
            .unwrap()
    }
}

/// One tunnel through the helper, told by its facts. A press starts it and
/// returns once it is up; a second press while it is up spends no new
/// one-time session. A disconnect returns once it is down. A
/// start that failed shows the helper's reason, and a login that failed
/// before the helper keeps its own code for the guidance. None of these is
/// told as an ending: they are the person's own doing.
#[test]
fn a_tunnel_follows_the_helpers_facts_through_press_and_disconnect() {
    let rig = rig();
    let now = at(T0);
    assert_eq!(rig.service.state(), VpnState::Disconnected);
    assert_eq!(rig.press_up(now), connected(None));
    assert!(rig.heard.tunnels_up.load(Ordering::SeqCst));
    assert!(matches!(
        rig.service.press(),
        Err(VpnState::Connected { .. })
    ));

    rig.helper.answer([down(TunnelEnd::Stopped)]);
    assert_eq!(rig.service.disconnect(), VpnState::Disconnected);

    rig.helper.answer([
        HelperFact::Tunnel(TunnelFact::Connecting),
        down(TunnelEnd::Failed("openconnect exited".into())),
    ]);
    let login = rig.service.press().unwrap();
    assert_eq!(
        rig.service.signed_in_at(login, Ok(cookie()), now),
        VpnState::Error(VpnError::Tunnel("openconnect exited".into()))
    );

    let login = rig.service.press().unwrap();
    let VpnState::Error(error) =
        rig.service
            .signed_in_at(login, Err(CampusVpnError::NeedsAccount), now)
    else {
        panic!("not an error state");
    };
    assert_eq!(error.code(), CampusVpnError::NeedsAccount.code());
    assert_eq!(
        rig.helper
            .calls()
            .iter()
            .filter(|call| matches!(call, Call::Start(_)))
            .count(),
        2
    );
    assert_eq!(rig.heard.notices(), []);

    // A helper that went away is no ending either; a missing one is the
    // install step, and a press spends nothing on it.
    rig.helper
        .tell([HelperFact::Lost(VpnError::HelperUnreachable("gone".into()))]);
    assert_eq!(rig.heard.notices(), []);
    rig.helper
        .answer([HelperFact::Lost(VpnError::HelperNotInstalled)]);
    assert_eq!(
        rig.service.press().err(),
        Some(VpnState::Error(VpnError::HelperNotInstalled))
    );
}

/// After an update the installed helper may be an older one, which the shell
/// tells as outdated, or (macOS) one launchd runs from another copy of the
/// app: a build folder, a disk image. That copy is not updated with this app
/// and stops for good once deleted, so with no tunnel up it is registered
/// again from this app; a tunnel it has up is left alone, and a helper that
/// does not say where it runs, or a shell with no own helper to compare
/// (Windows), is taken as is.
#[test]
fn an_older_helper_or_one_from_another_copy_is_installed_again() {
    let own = "/Applications/IsctCompanion.app/Contents/Resources/resources/vpn/isct-vpn-helper";
    let other = "/Users/me/IsctApp/target/debug/bundle/macos/IsctCompanion.app/Contents/Resources/resources/vpn/isct-vpn-helper";
    let rig = rig_with(Some(own.into()), TunnelFact::Down(None));
    let down = || TunnelFact::Down(None);
    rig.helper.tell([attached(Some(other), down())]);
    assert_eq!(
        rig.service.state(),
        VpnState::Error(VpnError::HelperElsewhere(other.into()))
    );
    rig.helper.tell([attached(Some(other), up(None))]);
    assert!(matches!(rig.service.state(), VpnState::Connected { .. }));
    rig.helper.tell([attached(Some(own), down())]);
    assert_eq!(rig.service.state(), VpnState::Disconnected);
    rig.helper.tell([attached(None, down())]);
    assert_eq!(rig.service.state(), VpnState::Disconnected);
    let windows = rig_with(None, TunnelFact::Down(None));
    windows.helper.tell([attached(Some(other), down())]);
    assert_eq!(windows.service.state(), VpnState::Disconnected);

    rig.helper
        .tell([HelperFact::Lost(VpnError::HelperOutdated)]);
    assert_eq!(
        rig.service.state(),
        VpnState::Error(VpnError::HelperOutdated)
    );
    // Reconnecting cannot fix any of them, so on-demand stops on them;
    // installing again does, so the card offers it.
    for error in [
        VpnError::HelperOutdated,
        VpnError::HelperElsewhere(other.into()),
        VpnError::HelperNotStarting,
    ] {
        assert!(hopeless(&error));
        assert!(error.install_fixes());
    }
    assert!(!VpnError::HelperNeedsApproval.install_fixes());
    // Installing again is what left it stuck.
    assert!(!VpnError::HelperRegistrationStuck.install_fixes());
}

/// The ending reminder comes once, inside the last ten minutes, with the
/// minutes left rounded up; not before, not again. The session's end itself
/// is the helper's fact, not a deadline of Core's.
#[test]
fn the_ending_reminder_comes_once_in_the_last_ten_minutes() {
    let end = at(1_793_696_107);
    let rig = rig_with(None, up(Some(end)));
    let minutes = |m: i64| end - Duration::minutes(m);
    assert_eq!(rig.service.next_due(), Some(minutes(10)));
    rig.service.due(minutes(11));
    assert_eq!(rig.heard.notices(), []);
    rig.service.due(minutes(10) + Duration::seconds(30));
    assert_eq!(rig.heard.notices(), [VpnNotice::EndingSoon { minutes: 10 }]);
    assert_eq!(rig.service.next_due(), None);
    rig.service.due(minutes(5));
    assert_eq!(rig.heard.notices(), []);
}

/// A tunnel that ends by itself is told; with on-demand on it is not news,
/// as the next use brings it back. One the helper cut though connections
/// were open through it (a forgotten SSH) is told even then: they are cut.
#[test]
fn an_ending_is_told_only_when_the_tunnel_ends_by_itself() {
    for (on_demand, end, notice) in [
        (false, TunnelEnd::Exited, Some(VpnNotice::Ended)),
        (false, TunnelEnd::Idle, Some(VpnNotice::Ended)),
        (true, TunnelEnd::Exited, None),
        (true, TunnelEnd::Idle, None),
        (true, TunnelEnd::Unused, Some(VpnNotice::Unused)),
        (false, TunnelEnd::Stopped, None),
    ] {
        let rig = rig_with(None, up(None));
        if on_demand {
            rig.service.set_on_demand(true);
        }
        rig.helper.tell([down(end.clone())]);
        assert_eq!(rig.heard.notices(), Vec::from_iter(notice), "{end:?}");
    }
}

/// Someone who keeps coming back soon after an idle ending is not signed in
/// over and over: the quiet time Core hands the helper grows 5, 10, 15
/// minutes, and a long pause or a forgotten tunnel brings it back to 5.
#[test]
fn the_idle_time_grows_when_a_tunnel_is_wanted_again_soon() {
    let rig = rig();
    let mut now = at(T0);
    let mut idle_after = |gap: i64, end: TunnelEnd| {
        now = minutes_after(now, gap);
        rig.press_up(now);
        let quiet = rig.quiet_minutes_of_last_start();
        now = minutes_after(now, quiet as i64);
        rig.helper.at(now);
        rig.helper.tell([down(end)]);
        quiet
    };
    assert_eq!(idle_after(0, TunnelEnd::Idle), 5);
    assert_eq!(idle_after(3, TunnelEnd::Idle), 10);
    assert_eq!(idle_after(3, TunnelEnd::Idle), 15);
    assert_eq!(idle_after(9, TunnelEnd::Idle), 15);
    assert_eq!(idle_after(11, TunnelEnd::Idle), 5);
    // Ended as forgotten, the next one starts at the first step again.
    assert_eq!(idle_after(1, TunnelEnd::Unused), 10);
    assert_eq!(idle_after(1, TunnelEnd::Idle), 5);
}

/// A standby demand signs in only while on-demand is on and no tunnel is up,
/// once for a burst, waits longer after each failure, and turns itself off
/// on what retrying cannot fix: each demand would otherwise post a refused
/// password again. Being offline only waits: no password was accepted, so
/// it never stops. A press meanwhile waits for the demand's sign-in.
#[test]
fn demands_sign_in_with_growing_waits_and_stop_on_what_cannot_work() {
    let start = at(T0);
    let rig = rig();
    let service = &rig.service;
    assert!(service.demand(start).is_none(), "off by default");
    service.set_on_demand(true);
    let login = service.demand(start).unwrap();
    assert!(service.demand(start).is_none(), "one sign-in at a time");
    assert!(matches!(service.press(), Err(VpnState::Connecting)));

    let offline = || Err(CampusVpnError::Unreachable("x".into()));
    let mut login = Some(login);
    let mut at_minute = 0;
    for wait in [1, 2, 5, 5] {
        service.signed_in_at(
            login.take().unwrap(),
            offline(),
            minutes_after(start, at_minute),
        );
        assert!(service
            .demand(minutes_after(start, at_minute + wait - 1))
            .is_none());
        at_minute += wait;
        login = service.demand(minutes_after(start, at_minute));
        assert!(login.is_some(), "minute {at_minute}");
    }
    assert!(service.on_demand(), "offline never gives up");
    assert_eq!(rig.heard.notices(), []);

    service.signed_in_at(
        login.take().unwrap(),
        Err(CampusVpnError::Rejected),
        minutes_after(start, 60),
    );
    assert_eq!(
        rig.heard.notices(),
        [VpnNotice::DemandStopped {
            code: "vpn_login_rejected"
        }]
    );
    assert!(!service.on_demand());
    assert_eq!(rig.helper.calls().last(), Some(&Call::Release));

    // The sign-in itself must never wait on standby.
    let bypass: Vec<_> = VpnService::standby_bypass_hosts().collect();
    for host in [
        f5::CAMPUS_APM_HOST,
        "portal.nap.gsic.titech.ac.jp",
        "rp.nap.gsic.titech.ac.jp",
    ] {
        assert!(bypass.contains(&host), "{host}");
    }
}

/// Logins the school accepts but whose tunnel keeps dying end on-demand, so
/// a broken tunnel does not post the password on every connection. A tunnel
/// up long enough clears that count.
#[test]
fn logins_that_never_last_give_up_and_lasting_ones_reset_the_count() {
    let start = at(T0);
    // A demanded tunnel that comes up at `minute` and goes after `lasting`.
    let round = |rig: &Rig, minute: i64, lasting: i64| {
        let now = minutes_after(start, minute);
        rig.helper.at(now);
        rig.helper.answer([HelperFact::Tunnel(up(None))]);
        let login = rig.service.demand(now).expect("a demand signs in");
        rig.service.signed_in_at(login, Ok(cookie()), now);
        rig.helper.at(minutes_after(now, lasting));
        rig.helper.tell([down(TunnelEnd::Exited)]);
    };
    let never_lasting = rig();
    never_lasting.service.set_on_demand(true);
    for minute in (0..i64::from(MAX_SPENT)).map(|n| n * 10) {
        round(&never_lasting, minute, 1);
    }
    assert_eq!(
        never_lasting.heard.notices().first(),
        Some(&VpnNotice::DemandStopped {
            code: "tunnel_failed"
        })
    );
    assert!(!never_lasting.service.on_demand());

    let lasting = rig();
    lasting.service.set_on_demand(true);
    for minute in (0..i64::from(MAX_SPENT) - 2).map(|n| n * 10) {
        round(&lasting, minute, 1);
    }
    round(&lasting, 40, STABLE_MINUTES);
    round(&lasting, 50, 1);
    round(&lasting, 60, 1);
    assert!(
        lasting.service.on_demand(),
        "a lasting tunnel restarted the count"
    );
    assert_eq!(lasting.heard.notices(), []);
}

/// Something touching the campus network every few minutes must not sign in
/// each time: on-demand signs in at most six times an hour by itself, says
/// until when it holds back, and a press is never held back.
#[test]
fn demands_sign_in_at_most_six_times_an_hour() {
    let start = at(T0);
    let rig = rig();
    let service = &rig.service;
    service.set_on_demand(true);
    let mut signed_in = vec![];
    for minute in 0..60 {
        let now = minutes_after(start, minute);
        if let Some(login) = service.demand(now) {
            signed_in.push(minute);
            service.signed_in_at(login, Err(CampusVpnError::Unreachable("x".into())), now);
        }
    }
    assert_eq!(signed_in, [0, 1, 3, 8, 13, 18]);
    assert_eq!(
        service.demand_paused_until(minutes_after(start, 30)),
        Some(minutes_after(start, 60))
    );
    let login = service.demand(minutes_after(start, 60)).unwrap();
    // The hour slides: the next frees up when the second one turns an hour.
    assert_eq!(
        service.demand_paused_until(minutes_after(start, 60)),
        Some(minutes_after(start, 61))
    );
    drop(login);
    assert!(service.on_demand(), "holding back is not giving up");
    assert!(service.press().is_ok());
}

/// Standby holds the campus routes, past the hosts Core reaches itself, only
/// while on-demand is on and the device is off the campus network, where
/// campus hosts are reached directly; a tunnel's own campus address, which
/// appears before Core knows it, must not read as the campus network. A move
/// onto campus while a tunnel is up counts once it is down, and the closed
/// tunnel's address still listed does not. Standby that failed, and a helper
/// that went away, are tried again after a while. A hold never reaches the
/// helper after the release that overtook it.
#[test]
fn standby_follows_on_demand_and_the_campus_network() {
    let start = at(T0);
    let apm: IpAddr = "131.112.12.180".parse().unwrap();
    let rig = rig();
    rig.helper
        .names
        .lock()
        .unwrap()
        .insert(f5::CAMPUS_APM_HOST.into(), vec![apm]);
    let hold = Call::Hold(vec![Ipv4Addr::new(131, 112, 12, 180)]);
    let science_tokyo_x: IpAddr = "2403:4440:40:61::5".parse().unwrap();
    let home: IpAddr = "192.168.1.20".parse().unwrap();
    let service = &rig.service;

    service.set_on_demand(true);
    assert!(rig.helper.calls().contains(&hold));
    service.network([science_tokyo_x]);
    assert!(service.on_campus());
    assert_eq!(rig.helper.calls(), [Call::Release]);
    assert!(service.demand(start).is_none());
    service.network([home]);
    assert!(rig.helper.calls().contains(&hold));

    // Mid-sign-in, the tunnel's address shows up first.
    let tunnel: IpAddr = "131.112.10.19".parse().unwrap();
    let login = service.demand(start).unwrap();
    service.network([home, tunnel]);
    assert!(!service.on_campus());
    rig.helper.answer([
        HelperFact::Tunnel(TunnelFact::Connecting),
        HelperFact::Tunnel(TunnelFact::Up {
            address: tunnel.to_string(),
            expires_at: None,
        }),
    ]);
    service.signed_in_at(login, Ok(cookie()), start);
    service.network([science_tokyo_x, tunnel]);
    assert!(!service.on_campus());
    rig.helper.calls();
    rig.helper.tell([HelperFact::Tunnel(TunnelFact::Down(Some(
        TunnelEnd::Exited,
    )))]);
    assert!(service.on_campus());
    assert_eq!(rig.helper.calls(), [Call::Release]);
    service.network([home, tunnel]);
    assert!(!service.on_campus());
    assert!(rig.helper.calls().contains(&hold));

    rig.helper.at(start);
    rig.helper
        .tell([HelperFact::StandbyFailed("no utun".into())]);
    let retry = start + Duration::seconds(STANDBY_RETRY_SECS);
    assert_eq!(service.next_due(), Some(retry));
    rig.helper.calls();
    service.due(retry);
    assert!(rig.helper.calls().contains(&hold));

    rig.helper
        .tell([HelperFact::Lost(VpnError::HelperUnreachable("gone".into()))]);
    let reopen = start + Duration::seconds(REOPEN_SECS[0]);
    assert_eq!(service.next_due(), Some(reopen));
    rig.helper.answer([attached(None, TunnelFact::Down(None))]);
    service.due(reopen);
    let calls = rig.helper.calls();
    assert_eq!(calls.first(), Some(&Call::Open));
    assert!(calls.contains(&hold), "a new helper holds no standby yet");

    // Turned off while standby looks its hosts up: the release goes out, and
    // the hold it overtook does not follow it.
    service.set_on_demand(false);
    let turning_off = Arc::downgrade(service);
    *rig.helper.while_resolving.lock().unwrap() = Some(Box::new(move || {
        turning_off.upgrade().unwrap().set_on_demand(false);
    }));
    rig.helper.calls();
    service.set_on_demand(true);
    let sent: Vec<Call> = rig
        .helper
        .calls()
        .into_iter()
        .filter(|call| matches!(call, Call::Hold(_) | Call::Release))
        .collect();
    assert_eq!(sent, [Call::Release]);
    assert!(!service.on_demand());
}

/// What a person pastes into the publisher list becomes the host to route:
/// a full article address must not be stored as a host that never resolves,
/// and junk must not reach the helper's routes.
#[test]
fn publishers_are_normalized_and_the_default_list_comes_back() {
    for (input, host) in [
        (
            "https://www.Nature.com/articles/s41586?x=1",
            "www.nature.com",
        ),
        ("  link.springer.com/  ", "link.springer.com"),
        ("http://user@pubs.acs.org:443/doi", "pubs.acs.org"),
        ("ieeexplore.ieee.org.", "ieeexplore.ieee.org"),
    ] {
        assert_eq!(normalize_publisher(input).as_deref(), Some(host), "{input}");
    }
    for junk in [
        "",
        "localhost",
        "exa mple.com",
        "-bad.com",
        "a..b",
        "a_b.com",
    ] {
        assert_eq!(normalize_publisher(junk), None, "{junk}");
    }
    assert_eq!(
        VpnService::publisher_names("nature.com"),
        ["nature.com", "www.nature.com"]
    );
    assert_eq!(
        VpnService::publisher_names("link.springer.com"),
        ["link.springer.com"]
    );

    let service = VpnService::new(Arc::new(FakeHelper::default()), None);
    assert!(service.publishers_are_default());
    assert_eq!(service.publishers().len(), DEFAULT_PUBLISHERS.len());
    service.set_publishers(Some(vec![
        "nature.com".into(),
        "https://nature.com/x".into(),
        "not a host".into(),
    ]));
    assert_eq!(service.publishers(), ["nature.com"]);
    assert!(!service.publishers_are_default());
    service.set_publishers(None);
    assert!(service.publishers_are_default());
}

/// The helper gets each publisher's addresses under both its names, each
/// once, as soon as the list changes; a campus address is routed already
/// and a name that does not resolve sends nothing.
#[test]
fn publisher_routes_carry_every_name_once() {
    let rig = rig();
    let shared: IpAddr = "162.159.135.42".parse().unwrap();
    rig.helper.names.lock().unwrap().extend([
        (
            "nature.com".to_string(),
            vec![shared, "131.112.1.1".parse().unwrap()],
        ),
        (
            "www.nature.com".to_string(),
            vec![shared, "2606:4700::6810:1".parse().unwrap()],
        ),
    ]);
    rig.service
        .set_publishers(Some(vec!["nature.com".into(), "gone.example".into()]));
    assert_eq!(
        rig.helper.calls(),
        [Call::Routes(
            vec!["162.159.135.42".parse().unwrap()],
            vec!["2606:4700::6810:1".parse().unwrap()]
        )]
    );
}
