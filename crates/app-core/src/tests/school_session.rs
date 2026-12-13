//! The session rules that need no school: the jar, the identity snapshot,
//! the account barrier and the web cookie queue. Sign-ins, verification and
//! reads are not simulated beyond a bare HTTP status
//! (`approach/school-sign-in-verification`): they
//! run against the real schools (`school_session__login.rs`, ignored by
//! default), in the dev app, and in `docs/verification/manual-checks.yaml`.
use super::*;
use std::time::Duration;

const EXTIC_SESSION: &str = "https://isct.ex-tic.com/auth/session";

#[test]
fn a_jar_keeps_session_cookies_and_refuses_a_public_suffix() {
    let url = Url::parse("https://portal.nap.gsic.titech.ac.jp/GetAccess/Login").unwrap();
    let mut jar = Jar::default();
    jar.store(
        &url,
        &[
            "AUTH_SESSION_ID=a; Domain=.titech.ac.jp; Path=/; HttpOnly".into(),
            "wide=1; Domain=ac.jp; Path=/".into(),
            "gone=1; Path=/; Max-Age=0".into(),
        ],
    );
    let kyomu = Url::parse("https://kyomu0.gakumu.titech.ac.jp/Titech/Default.aspx").unwrap();
    assert_eq!(jar.header(&kyomu).as_deref(), Some("AUTH_SESSION_ID=a"));
    // Identity cookies are session cookies: a saved jar must keep them.
    let restored = Jar::load(&jar.save().unwrap()).unwrap();
    assert_eq!(
        restored.header(&kyomu).as_deref(),
        Some("AUTH_SESSION_ID=a")
    );
}

#[test]
fn a_snapshot_keeps_the_last_value_and_writes_a_lifetime_as_an_absolute_expiry() {
    let now = DateTime::parse_from_rfc3339("2026-11-01T00:00:00Z")
        .unwrap()
        .to_utc();
    let from = |line: &str| WebCookie {
        url: "https://isct.ex-tic.com/auth/session".into(),
        set_cookie: line.into(),
    };
    let snapshot = Snapshot::from_responses(
        vec![
            from("_exgen_idp_session=anon; path=/; secure"),
            from("_exgen_idp_session=signed; path=/; secure"),
            from("dropped=x; path=/; Max-Age=0"),
            from("kept=1; path=/; Max-Age=60"),
        ],
        now,
    );
    let lines: Vec<_> = snapshot
        .cookies
        .iter()
        .map(|cookie| cookie.set_cookie.as_str())
        .collect();
    assert_eq!(
        lines,
        [
            "_exgen_idp_session=signed; path=/; secure",
            "kept=1; path=/; Expires=Sun, 01 Nov 2026 00:01:00 GMT"
        ]
    );
}

// The barrier waits for every permit, no permit (not even one of the
// running generation, for a vault write) is issued while it runs, and it
// reopens one generation on.
#[tokio::test]
async fn the_account_barrier_drains_permits_before_the_next_generation() {
    let owner = Owner::new();
    let permit = owner.permit().unwrap();
    assert_eq!(permit.generation(), 1);
    let closing = {
        let owner = owner.clone();
        tokio::spawn(async move {
            let closed = owner.close().await;
            let during = owner.permit().is_none();
            drop(closed);
            during
        })
    };
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert!(permit.is_cancelled(), "the barrier cancels the reads");
    assert!(
        owner.permit_of(1).is_none(),
        "no write begins once it started"
    );
    assert!(!closing.is_finished(), "it waits for the permit");
    drop(permit);
    assert!(closing.await.unwrap());
    assert_eq!(owner.permit().unwrap().generation(), 2);
    assert!(owner.permit_of(1).is_none());
}

/// A web view's cookie store that records what Core asked of it. A write
/// waits at its gate while the gate is shut.
struct WebStore {
    calls: Mutex<Vec<String>>,
    writes: Mutex<Vec<Vec<WebCookie>>>,
    /// Clears of every school website.
    clears: Mutex<usize>,
    gate: tokio::sync::Semaphore,
    /// What a read of the store answers.
    held: Mutex<Vec<WebCookieRead>>,
}

impl WebStore {
    fn open() -> Arc<Self> {
        let store = Self::shut();
        store.release();
        store
    }

    fn shut() -> Arc<Self> {
        Arc::new(Self {
            calls: Mutex::default(),
            writes: Mutex::default(),
            clears: Mutex::default(),
            gate: tokio::sync::Semaphore::new(0),
            held: Mutex::default(),
        })
    }

    /// Lets every write through from now on.
    fn release(&self) {
        self.gate
            .add_permits(tokio::sync::Semaphore::MAX_PERMITS / 2);
    }
}

impl WebCookieSeed for WebStore {
    fn write(&self, cookies: Vec<WebCookie>) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async move {
            let _pass = self
                .gate
                .acquire()
                .await
                .map_err(|error| error.to_string())?;
            self.calls.lock().unwrap().push("write".into());
            self.writes.lock().unwrap().push(cookies);
            Ok(())
        })
    }

    fn read(&self) -> BoxFuture<'_, Result<Vec<WebCookieRead>, String>> {
        Box::pin(async move {
            self.calls.lock().unwrap().push("read".into());
            Ok(self.held.lock().unwrap().clone())
        })
    }

    fn clear(&self) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async move {
            self.calls.lock().unwrap().push("clear".into());
            *self.clears.lock().unwrap() += 1;
            Ok(())
        })
    }
}

// The queue never moves past a call the platform has not answered: the
// caller stops waiting after SEED_WAIT, the store becomes unusable after
// WEB_STORE_LIMIT, and the clear queued behind runs only once the write
// answers. A write queued before an account's admission closed is dropped.
#[tokio::test(start_paused = true)]
async fn the_web_queue_never_lets_a_later_call_overtake_an_unanswered_one() {
    let store = WebStore::shut();
    let queue = WebQueue::default();
    assert!(queue.attach(store.clone()));
    let tasks = RuntimeTasks::default();
    let cookie = || {
        vec![WebCookie {
            url: EXTIC_SESSION.into(),
            set_cookie: "_idp=t1; path=/".into(),
        }]
    };
    let mut first = queue.write(
        &tasks,
        SchoolAuthProfile::Science,
        cookie(),
        Box::new(|| true),
    );
    assert!(
        tokio::time::timeout(SEED_WAIT, &mut first).await.is_err(),
        "the caller stops waiting; the write stays queued"
    );
    queue.close_admission(&[SchoolAuthProfile::Science]);
    let mut clear = queue.clear(&tasks);
    tokio::time::sleep(WEB_STORE_LIMIT).await;
    assert!(!queue.usable(), "past its limit the store takes no write");
    let refused = queue.write(
        &tasks,
        SchoolAuthProfile::TokyoTech,
        cookie(),
        Box::new(|| true),
    );
    assert_eq!(refused.await.unwrap(), Err(WebError::Unavailable));
    assert!(
        tokio::time::timeout(Duration::from_secs(60), &mut clear)
            .await
            .is_err(),
        "the clear waits behind the unanswered write"
    );
    assert_eq!(*store.clears.lock().unwrap(), 0);
    store.release();
    assert_eq!(first.await.unwrap(), Ok(()));
    assert_eq!(clear.await.unwrap(), Ok(()));
    assert_eq!(*store.calls.lock().unwrap(), ["write", "clear"]);
    assert_eq!(queue.storage(), 1, "a confirmed clear moves the store on");
    assert!(queue.usable());

    // Queued under the old admission, or no longer the identity to write:
    // answered without reaching the platform.
    let stale = queue.write(
        &tasks,
        SchoolAuthProfile::Science,
        cookie(),
        Box::new(|| true),
    );
    queue.close_admission(&[SchoolAuthProfile::Science]);
    assert_eq!(stale.await.unwrap(), Err(WebError::Stale));
    let replaced = queue.write(
        &tasks,
        SchoolAuthProfile::Science,
        cookie(),
        Box::new(|| false),
    );
    assert_eq!(replaced.await.unwrap(), Err(WebError::Stale));
    assert_eq!(store.writes.lock().unwrap().len(), 1);
}

// Core's shutdown ends the queue at once when it is idle, and waits for a
// call the platform was handed only until that call's limit.
#[tokio::test(start_paused = true)]
async fn the_web_queue_ends_with_core() {
    let idle = WebQueue::default();
    idle.attach(WebStore::open());
    let tasks = RuntimeTasks::default();
    let written = idle.write(
        &tasks,
        SchoolAuthProfile::Science,
        Vec::new(),
        Box::new(|| true),
    );
    assert_eq!(written.await.unwrap(), Ok(()));
    let started = tokio::time::Instant::now();
    tasks.close();
    tasks.wait().await;
    assert_eq!(started.elapsed(), Duration::ZERO);

    let busy = WebQueue::default();
    busy.attach(WebStore::shut());
    let tasks = RuntimeTasks::default();
    let _pending = busy.write(
        &tasks,
        SchoolAuthProfile::Science,
        Vec::new(),
        Box::new(|| true),
    );
    tokio::task::yield_now().await;
    let started = tokio::time::Instant::now();
    tasks.close();
    tasks.wait().await;
    assert_eq!(started.elapsed(), WEB_STORE_LIMIT);
}

// A clear covers both accounts' websites (adpt-isct's table), and no
// other site.
#[test]
fn a_clear_covers_every_school_website_and_no_other() {
    for domain in [
        "lms.s.isct.ac.jp",
        ".isct.ac.jp",
        "isct.ac.jp",
        "isct.ex-tic.com",
        "portal.nap.gsic.titech.ac.jp",
        ".titech.ac.jp",
        "kyomu0.gakumu.titech.ac.jp",
    ] {
        assert!(is_school_domain(domain), "{domain}");
    }
    for domain in ["notisct.ac.jp", "example.com", "ac.jp"] {
        assert!(!is_school_domain(domain), "{domain}");
    }
}

/// A vault that keeps what it is given.
#[derive(Clone, Default)]
pub(crate) struct MemoryVault(Arc<Mutex<std::collections::HashMap<String, String>>>);

impl crate::ports::SecretVault for MemoryVault {
    fn store(&self, account: &str, secret: &str) -> Result<(), crate::ports::SecretError> {
        self.0.lock().unwrap().insert(account.into(), secret.into());
        Ok(())
    }

    fn load(&self, account: &str) -> Result<Option<String>, crate::ports::SecretError> {
        Ok(self.0.lock().unwrap().get(account).cloned())
    }

    fn delete(&self, account: &str) -> Result<(), crate::ports::SecretError> {
        self.0.lock().unwrap().remove(account);
        Ok(())
    }
}

/// A vault that holds nothing: an account never set up.
pub(crate) struct NoVault;

impl crate::ports::SecretVault for NoVault {
    fn store(&self, _account: &str, _secret: &str) -> Result<(), crate::ports::SecretError> {
        Ok(())
    }

    fn load(&self, _account: &str) -> Result<Option<String>, crate::ports::SecretError> {
        Ok(None)
    }

    fn delete(&self, _account: &str) -> Result<(), crate::ports::SecretError> {
        Ok(())
    }
}

// Drive the operation's verdict directly. The real session runner still owns
// the instance, retry, cancellation and account permit. No school page is needed.
struct LocalRead<F>(F);

impl<F, Fut> Operation for LocalRead<F>
where
    F: FnMut(Attempt) -> Fut + Send,
    Fut: std::future::Future<Output = Result<u64, NetError>> + Send + 'static,
{
    type Output = u64;
    type Error = NetError;

    fn attempt(&mut self, attempt: Attempt) -> BoxFuture<'_, Result<u64, NetError>> {
        Box::pin((self.0)(attempt))
    }
}

#[tokio::test]
async fn overlapping_lms_expirations_share_recovery_and_replay_each_read_only_once() {
    let site = Site::Lms;
    let profile = site.profile();
    for replacement_available in [true, false] {
        let sessions = SchoolSessions::ready(None, Arc::new(SchoolAuthService::new(NoVault)));
        let old = Arc::new(AtomicU64::new(0));
        let all_on_old = Arc::new(tokio::sync::Barrier::new(4));
        let replay_started = tokio_util::sync::CancellationToken::new();
        let mut reads = tokio::task::JoinSet::new();
        for index in 0..4 {
            let sessions = sessions.clone();
            let old = old.clone();
            let all_on_old = all_on_old.clone();
            let replay_started = replay_started.clone();
            reads.spawn(async move {
                let mut count = 0;
                let mut op = LocalRead(|attempt: Attempt| {
                    count += 1;
                    let replay = count == 2;
                    assert!(count <= 2, "one replay per read");
                    let old = old.clone();
                    let all_on_old = all_on_old.clone();
                    let replay_started = replay_started.clone();
                    if replay && index == 0 {
                        if replacement_available {
                            // The site has recovered before the other three old replies land.
                            sessions.0.site(site).install_restored(Jar::default(), 0);
                        }
                        replay_started.cancel();
                    }
                    async move {
                        let instance = attempt.instance().await?;
                        if replay {
                            assert_ne!(instance, old.load(Ordering::SeqCst));
                            return Ok(instance);
                        }
                        if index == 0 {
                            old.store(instance, Ordering::SeqCst);
                        }
                        all_on_old.wait().await;
                        assert_eq!(instance, old.load(Ordering::SeqCst));
                        if index != 0 {
                            replay_started.cancelled().await;
                        }
                        Err(NetError::SignInRequired)
                    }
                });
                let permit = sessions.permit(profile).unwrap();
                let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
                let outcome = sessions.run(site, &permit, deadline, &mut op).await;
                assert_eq!(count, 2);
                outcome
            });
        }
        let mut replacements = std::collections::HashSet::new();
        while let Some(done) = reads.join_next().await {
            let result = done.unwrap();
            if replacement_available {
                replacements.insert(result.unwrap());
            } else {
                assert!(
                    matches!(
                        result,
                        Err(RunError::Blocked(Blocked {
                            wait: crate::plan::AccountWait::Person,
                            ..
                        }))
                    ),
                    "{result:?}"
                );
            }
        }
        assert_eq!(replacements.len(), usize::from(replacement_available));
        let identity = &sessions.0.account(profile).identity;
        assert_eq!(
            identity.sign_ins_started(),
            u64::from(!replacement_available)
        );
    }
}

#[tokio::test]
async fn signing_out_cancels_active_and_queued_reads_and_isolates_late_cookies() {
    let site = Site::Kyomu;
    let profile = site.profile();
    let sessions = SchoolSessions::ready(None, Arc::new(SchoolAuthService::new(NoVault)));
    sessions.0.restore(profile).await;
    let (started, mut requests) = tokio::sync::mpsc::unbounded_channel();
    let (polled, mut waiting) = tokio::sync::mpsc::unbounded_channel();
    let mut reads = tokio::task::JoinSet::new();
    for _ in 0..2 {
        let sessions = sessions.clone();
        let started = started.clone();
        let polled = polled.clone();
        let permit = sessions.permit(profile).unwrap();
        reads.spawn(async move {
            let mut work = LocalRead(|attempt: Attempt| {
                let started = started.clone();
                async move {
                    let instance = attempt.instance().await?;
                    started.send((attempt, instance)).unwrap();
                    std::future::pending().await
                }
            });
            let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
            let read = sessions.run(site, &permit, deadline, &mut work);
            tokio::pin!(read);
            tokio::select! {
                biased;
                done = &mut read => return done,
                _ = std::future::ready(()) => {}
            }
            polled.send(()).unwrap();
            read.await
        });
    }
    drop(started);
    drop(polled);
    // Both reads have been polled: one awaits its answer and one its site slot.
    for _ in 0..2 {
        tokio::time::timeout(Duration::from_secs(5), waiting.recv())
            .await
            .unwrap()
            .unwrap();
    }
    let (old, old_instance) = tokio::time::timeout(Duration::from_secs(5), requests.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(sessions.sign_out(profile).await, Ok(true));
    while let Some(done) = reads.join_next().await {
        assert!(matches!(done.unwrap(), Err(RunError::Cancelled)));
    }
    assert!(
        requests.recv().await.is_none(),
        "the queued read never started"
    );
    assert!(old.write_permit().is_none());

    sessions.assume_configured(profile);
    sessions.0.site(site).install_restored(Jar::default(), 0);
    let url = Url::parse("https://example.test/stream").unwrap();
    // A streamed response may deliver its Set-Cookie after the next account opens.
    old.store_cookies(&url, &["late=old; Path=/; Secure".into()]);
    let mut read = LocalRead(move |attempt: Attempt| {
        let url = url.clone();
        async move {
            assert!(attempt.cookie_header(&url).await?.is_none());
            attempt.instance().await
        }
    });
    let permit = sessions.permit(profile).unwrap();
    assert_ne!(permit.generation(), old.account_generation());
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let instance = sessions
        .run(site, &permit, deadline, &mut read)
        .await
        .unwrap();
    assert_ne!(instance, old_instance);
}

// The school refused a session just recovered from the identity: the
// anomaly pause stops silent SSO as well as sign-ins on Core's own, so sync
// holds every key that needs a session by the facts alone (`AccountFacts`),
// and the executor's `ready` follows the same rule. The identity is not
// invalidated: its snapshot is kept and serves again once the pause ends.
#[tokio::test]
async fn an_anomaly_pause_stops_silent_sso_but_keeps_the_identity() {
    let sessions = SchoolSessions::new(None, Arc::new(SchoolAuthService::new(NoVault)));
    let profile = SchoolAuthProfile::Science;
    sessions.0.restore(profile).await;
    let identity = &sessions.0.account(profile).identity;
    identity.set_configured(true);
    let generation = identity
        .restore(
            Snapshot {
                cookies: vec![WebCookie {
                    url: EXTIC_SESSION.into(),
                    set_cookie: "_idp=t1; path=/; secure".into(),
                }],
                ..Snapshot::default()
            },
            false,
        )
        .unwrap();
    let facts = sessions.account_facts(profile);
    assert!(facts.admitted && facts.identity && facts.sites.is_empty());
    assert_eq!(facts.sign_in, SignInAdmission::Allowed);

    let site = Site::Lms;
    let mut calls = 0;
    let mut read = LocalRead(|attempt: Attempt| {
        calls += 1;
        assert!(calls <= 2, "another expiry must end recovery");
        // Each attempt has an available instance; both report expiry.
        sessions
            .0
            .site(site)
            .install_restored(Jar::default(), generation);
        async move {
            attempt.instance().await?;
            Err(NetError::SignInRequired)
        }
    });
    let permit = sessions.permit(profile).unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let end = sessions.run(site, &permit, deadline, &mut read).await;
    assert!(
        matches!(
            end,
            Err(RunError::Blocked(Blocked {
                wait: crate::plan::AccountWait::Paused { .. },
                ..
            }))
        ),
        "{end:?}"
    );
    assert_eq!(calls, 2);
    assert_eq!(identity.sign_ins_started(), 0);
    let facts = sessions.account_facts(profile);
    assert!(!facts.identity, "no SSO on Core's own during the pause");
    assert!(matches!(facts.sign_in, SignInAdmission::Paused { .. }));
    assert!(identity.snapshot().is_none());
    assert!(identity.persisted().is_some(), "the snapshot is kept");

    assert!(identity.expire_pause(tokio::time::Instant::now() + RETRY_NOT_BEFORE));
    assert!(sessions.account_facts(profile).identity);
    assert_eq!(identity.snapshot().map(|(_, at)| at), Some(generation));
}

// Credential Manager refuses a session past one item's limit, as every real
// Tokyo Tech session with its site jars is. The session still comes back after
// a relaunch, unverified, with the web's site session and the web's own
// identity beside it; a sign-out leaves none of its items behind and forgets
// the web's records too.
#[tokio::test]
async fn a_session_too_long_for_one_vault_item_comes_back_after_a_relaunch() {
    let profile = SchoolAuthProfile::Science;
    let vault = crate::secret_parts::tests::LimitedVault::with_limit(Some(1280));
    let auth = Arc::new(SchoolAuthService::new(vault.clone()));
    let sessions = SchoolSessions::new(None, auth);
    sessions.0.restore(profile).await;
    let long = format!("_idp={}; path=/; secure", "t".repeat(4000));
    let identity = &sessions.0.account(profile).identity;
    identity.set_configured(true);
    identity
        .restore(
            Snapshot {
                cookies: vec![WebCookie {
                    url: EXTIC_SESSION.into(),
                    set_cookie: long.clone(),
                }],
                ..Snapshot::default()
            },
            false,
        )
        .unwrap();
    let generation = sessions.account_generation(profile);
    {
        let mut web = sessions.0.account(profile).web.lock().unwrap();
        web.site = Some(cookies::Record::new(
            cookies::Origin::here(cookies::Shell::Web),
            generation,
            cookies::RecordState::confirmed_now(),
            vec![WebCookie {
                url: "https://lms.s.isct.ac.jp/2025".into(),
                set_cookie: "MoodleSession=m; Path=/2025; Secure".into(),
            }],
        ));
        web.identity = Some(cookies::Record::new(
            cookies::Origin::here(cookies::Shell::Web),
            generation,
            cookies::RecordState::confirmed_now(),
            cookies::IdentityBody {
                cookies: vec![WebCookie {
                    url: EXTIC_SESSION.into(),
                    set_cookie: "_idp=web; path=/; secure".into(),
                }],
                account: None,
            },
        ));
    }
    sessions.0.persist(profile, generation).await;
    assert!(vault.parts() > 1, "spread over several items");

    let auth = Arc::new(SchoolAuthService::new(vault.clone()));
    let relaunched = SchoolSessions::new(None, auth);
    relaunched.0.restore(profile).await;
    let (snapshot, _) = relaunched.0.account(profile).identity.snapshot().unwrap();
    assert_eq!(snapshot.cookies[0].set_cookie, long);
    assert_eq!(
        relaunched.fresh(profile),
        None,
        "unverified after a relaunch"
    );
    {
        let web = relaunched.0.account(profile).web.lock().unwrap();
        let site = web.site.as_ref().unwrap();
        assert_eq!(site.state, cookies::RecordState::Unconfirmed);
        assert!(site.intact());
        assert_eq!(
            web.identity.as_ref().map(|record| record.state),
            Some(cookies::RecordState::Unconfirmed)
        );
    }

    assert_eq!(relaunched.sign_out(profile).await, Ok(true));
    assert_eq!(vault.parts(), 0);
    {
        let web = relaunched.0.account(profile).web.lock().unwrap();
        assert!(web.site.is_none() && web.identity.is_none());
    }
    assert_eq!(
        crate::ports::SecretVault::load(&vault, "school-session-science"),
        Ok(None)
    );
}

/// A vault whose read of the saved credentials waits for the test, or is
/// refused as a denied keychain refuses it.
#[derive(Clone, Default)]
struct HeldVault(Arc<HeldVaultState>);

#[derive(Default)]
struct HeldVaultState {
    items: std::sync::Mutex<std::collections::HashMap<String, String>>,
    held: std::sync::Mutex<bool>,
    released: std::sync::Condvar,
    reading: std::sync::atomic::AtomicBool,
    denied: std::sync::atomic::AtomicBool,
}

impl HeldVault {
    fn hold(&self, held: bool) {
        *self.0.held.lock().unwrap() = held;
        self.0.released.notify_all();
    }
}

impl crate::ports::SecretVault for HeldVault {
    fn store(&self, account: &str, secret: &str) -> Result<(), crate::ports::SecretError> {
        self.0
            .items
            .lock()
            .unwrap()
            .insert(account.into(), secret.into());
        Ok(())
    }
    fn load(&self, account: &str) -> Result<Option<String>, crate::ports::SecretError> {
        if account == "school-accounts" {
            self.0.reading.store(true, Ordering::SeqCst);
            let mut held = self.0.held.lock().unwrap();
            while *held {
                held = self.0.released.wait(held).unwrap();
            }
            if self.0.denied.load(Ordering::SeqCst) {
                return Err(crate::ports::SecretError::Access("denied".into()));
            }
        }
        Ok(self.0.items.lock().unwrap().get(account).cloned())
    }
    fn delete(&self, account: &str) -> Result<(), crate::ports::SecretError> {
        self.0.items.lock().unwrap().remove(account);
        Ok(())
    }
}

fn saved_credentials() -> crate::school_auth::SchoolCredentials {
    crate::school_auth::SchoolCredentials {
        username: "student".into(),
        password: "password".into(),
        otp_secret: "JBSWY3DPEHPK3PXP".into(),
        matrix: String::new(),
    }
}

// While a Connect reads the vault nothing runs for its account, and a
// background read must not start a sign-in in that window: it would send the
// saved password right before the Connect sends the person's.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_background_read_starts_no_sign_in_while_a_connect_reads_the_vault() {
    let profile = SchoolAuthProfile::Science;
    let vault = HeldVault::default();
    let auth = Arc::new(SchoolAuthService::new(vault.clone()));
    auth.promote(profile, &saved_credentials()).unwrap();
    let sessions = SchoolSessions::new(None, auth);
    sessions.assume_configured(profile);
    // Saving read the item too: what counts from here on is the Connect's.
    vault.0.reading.store(false, Ordering::SeqCst);
    vault.hold(true);

    let connect = tokio::spawn({
        let sessions = sessions.clone();
        async move { sessions.connect(profile, saved_credentials()).await }
    });
    while !vault.0.reading.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }

    let identity = &sessions.0.account(profile).identity;
    let seen = identity.generation();
    let background = tokio::spawn({
        let sessions = sessions.clone();
        async move {
            sessions
                .0
                .sign_in(profile, seen, identity::How::Background)
                .await
        }
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    let started = identity.sign_ins_started();
    let shown = sessions.snapshot().profile(profile).state;
    // Released first: a failed assertion must not leave a read blocked.
    vault.hold(false);
    assert_eq!(started, 0);
    assert_eq!(shown, SchoolSessionState::SigningIn);
    let _ = connect.await.unwrap();
    let _ = tokio::time::timeout(Duration::from_secs(30), background)
        .await
        .expect("the background read goes on once the Connect has its sign-in");
    assert!(identity.sign_ins_started() >= 1);
}

// A Retry whose vault read is refused says so: the caller gets a snapshot
// with the reason, not the one from before the Retry.
#[tokio::test]
async fn a_retry_the_vault_refuses_says_why() {
    let profile = SchoolAuthProfile::Science;
    let vault = HeldVault::default();
    let auth = Arc::new(SchoolAuthService::new(vault.clone()));
    auth.promote(profile, &saved_credentials()).unwrap();
    let sessions = SchoolSessions::new(None, auth);
    sessions.assume_configured(profile);
    let before = sessions.snapshot();

    vault.0.denied.store(true, Ordering::SeqCst);
    let after = sessions.retry(profile).await;
    assert!(after.revision > before.revision);
    let session = after.profile(profile);
    assert_eq!(session.state, SchoolSessionState::Unavailable);
    assert_eq!(
        session.problem.as_ref().map(|problem| problem.kind),
        Some(SchoolSignInProblemKind::CredentialStore)
    );
    assert!(session.retry_at.is_some());
    assert_eq!(session.presentation.recovery, [SignInRecovery::Retry]);
    assert_eq!(sessions.0.account(profile).identity.sign_ins_started(), 1);
    assert!(sessions.0.account(profile).identity.configured());
}

// An account that counts as saved while the vault holds no credentials for
// it signs in once, finds none, and is not configured from then on: the next
// background read starts no sign-in. Each sign-in moves the credential facts,
// so one that kept the account configured would wake sync to sign in again,
// forever.
#[tokio::test]
async fn an_account_whose_credentials_are_gone_is_signed_in_once() {
    let profile = SchoolAuthProfile::TokyoTech;
    let auth = Arc::new(SchoolAuthService::new(HeldVault::default()));
    let sessions = SchoolSessions::new(None, auth);
    sessions.assume_configured(profile);
    let identity = &sessions.0.account(profile).identity;

    for _ in 0..2 {
        let seen = identity.generation();
        let ended = sessions
            .0
            .sign_in(profile, seen, identity::How::Background)
            .await;
        assert!(matches!(ended, Err(identity::Ended::NotConfigured)));
    }
    assert_eq!(identity.sign_ins_started(), 1);
    assert!(!identity.configured());
}

// A background sign-in the school stops before any secret went out (here
// its first page answers HTTP 403, a bare status) says nothing about the
// credentials, so no refusal is kept; it pauses instead, and sync holds the
// account's reads by that pause. Without it nothing sync holds on changes
// while every sign-in moves the credential facts: the account's keys would
// sign in again at once, forever.
#[tokio::test]
async fn a_sign_in_stopped_before_sending_anything_pauses() {
    let profile = SchoolAuthProfile::Science;
    let auth = Arc::new(SchoolAuthService::new(MemoryVault::default()));
    auth.promote(profile, &saved_credentials()).unwrap();
    let sessions = SchoolSessions::with_transport(
        Arc::new(crate::net::one_answer::OneAnswer {
            status: 403,
            content_type: "text/html; charset=utf-8",
            body: "",
        }),
        auth,
    );
    sessions.assume_configured(profile);
    let identity = &sessions.0.account(profile).identity;

    for _ in 0..2 {
        let seen = identity.generation();
        let ended = sessions
            .0
            .sign_in(profile, seen, identity::How::Background)
            .await;
        assert!(
            matches!(ended, Err(identity::Ended::Unavailable(_))),
            "{ended:?}"
        );
    }
    assert_eq!(identity.sign_ins_started(), 1);
    assert!(sessions.0.auth.refusal(profile).is_none());
    assert!(matches!(
        sessions.account_facts(profile).sign_in,
        identity::SignInAdmission::Paused { .. }
    ));
}

/// A vault that refuses writes of the saved credentials past
/// `credential_writes` (unlimited when `None`), as a declined Keychain
/// consent refuses them.
#[derive(Clone, Default)]
struct RefusingVault {
    items: MemoryVault,
    credential_writes: Arc<Mutex<Option<usize>>>,
}

impl crate::ports::SecretVault for RefusingVault {
    fn store(&self, account: &str, secret: &str) -> Result<(), crate::ports::SecretError> {
        if account == "school-accounts" {
            if let Some(left) = self.credential_writes.lock().unwrap().as_mut() {
                if *left == 0 {
                    return Err(crate::ports::SecretError::Access("denied".into()));
                }
                *left -= 1;
            }
        }
        self.items.store(account, secret)
    }
    fn load(&self, account: &str) -> Result<Option<String>, crate::ports::SecretError> {
        self.items.load(account)
    }
    fn delete(&self, account: &str) -> Result<(), crate::ports::SecretError> {
        self.items.delete(account)
    }
}

// A reset deletes both accounts' credentials last, one after the other. When
// the second delete is refused, the first account is done: it is not left
// waiting for a sign-out it already finished, after a relaunch neither, and
// signing the second out again finishes it.
#[tokio::test]
async fn a_reset_finishes_each_account_whose_credentials_went() {
    let (science, tokyo) = (SchoolAuthProfile::Science, SchoolAuthProfile::TokyoTech);
    let dir = std::env::temp_dir().join(format!("school-sign-out-{}", uuid::Uuid::new_v4()));
    let status = dir.join("school-credential-status.json");
    let vault = RefusingVault::default();
    let auth = || {
        Arc::new(SchoolAuthService::with_status_cache(
            vault.clone(),
            status.clone(),
        ))
    };
    let first = auth();
    first.promote(science, &saved_credentials()).unwrap();
    let matrix = crate::school_auth::SchoolCredentials {
        matrix: "A".repeat(70),
        otp_secret: String::new(),
        ..saved_credentials()
    };
    first.promote(tokyo, &matrix).unwrap();
    let sessions = SchoolSessions::new(None, first);

    *vault.credential_writes.lock().unwrap() = Some(1);
    assert!(matches!(
        sessions.reset(true, true).await,
        Err(SchoolAuthError::SignOutIncomplete(_))
    ));
    assert!(!sessions.sign_out_pending(science));
    assert!(!sessions.0.auth.configured(science));
    assert!(sessions.sign_out_pending(tokyo));
    assert!(sessions.0.auth.configured(tokyo), "credentials go last");
    let snapshot = sessions.snapshot();
    let pending = &snapshot.profile(tokyo).presentation;
    assert_eq!(pending.recovery, [SignInRecovery::FinishSignOut]);
    let relaunched = SchoolSessions::new(None, auth());
    assert!(!relaunched.sign_out_pending(science) && relaunched.sign_out_pending(tokyo));

    *vault.credential_writes.lock().unwrap() = None;
    assert_eq!(sessions.sign_out(tokyo).await, Ok(true));
    assert!(!sessions.sign_out_pending(tokyo));
    assert!(sessions
        .snapshot()
        .profile(tokyo)
        .presentation
        .recovery
        .is_empty());
    assert!(!sessions.0.auth.configured(tokyo));
    let relaunched = SchoolSessions::new(None, auth());
    assert!(PROFILES
        .iter()
        .all(|profile| !relaunched.sign_out_pending(*profile)));
    std::fs::remove_dir_all(dir).unwrap();
}

// A revision always carries the view it was numbered with: shells keep the
// highest revision they saw, so a higher revision with an older view (an
// account stuck on "signing in") must be impossible, however publishes and
// reads interleave. An unchanged view keeps its revision.
#[test]
fn a_school_session_revision_always_carries_its_own_view() {
    let sessions = SchoolSessions::new(None, Arc::new(SchoolAuthService::new(NoVault)));
    let first = sessions.snapshot();
    assert_eq!(sessions.snapshot(), first);

    let seen = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for thread in 0..4 {
            let (sessions, seen) = (&sessions, &seen);
            scope.spawn(move || {
                for step in 0..300 {
                    let identity = &sessions.0.account(SchoolAuthProfile::Science).identity;
                    identity.set_configured((thread + step) % 2 == 0);
                    sessions.0.publish();
                    let snapshot = sessions.snapshot();
                    seen.lock().unwrap().push(snapshot);
                }
            });
        }
    });
    let mut views = std::collections::BTreeMap::new();
    for snapshot in seen.into_inner().unwrap() {
        let view = views
            .entry(snapshot.revision)
            .or_insert_with(|| snapshot.profiles.clone());
        assert_eq!(*view, snapshot.profiles, "revision {}", snapshot.revision);
    }
    let last = sessions.snapshot();
    assert!(last.revision > first.revision);
    assert_eq!(
        last.profiles.science.state,
        if sessions
            .0
            .account(SchoolAuthProfile::Science)
            .identity
            .configured()
        {
            SchoolSessionState::Normal
        } else {
            SchoolSessionState::NotConfigured
        }
    );
}

fn web_read(url: &str, name: &str, value: &str, domain: &str) -> WebCookieRead {
    WebCookieRead {
        url: url.into(),
        name: name.into(),
        value: value.into(),
        domain: Some(domain.into()),
        path: Some("/".into()),
        secure: Some(true),
        http_only: Some(true),
        expires: None,
    }
}

// A record whose bytes changed on disk is dropped as corrupt, never taken as
// a session; the account's other records still come back. An identity the
// school had found invalid comes back invalid, so no cold view gets it.
#[tokio::test]
async fn a_corrupt_record_is_dropped_and_an_invalid_identity_stays_invalid() {
    let profile = SchoolAuthProfile::Science;
    let vault = crate::secret_parts::tests::LimitedVault::with_limit(None);
    let sessions = SchoolSessions::new(None, Arc::new(SchoolAuthService::new(vault.clone())));
    sessions.0.restore(profile).await;
    let identity = &sessions.0.account(profile).identity;
    let generation = identity
        .restore(
            Snapshot {
                cookies: vec![WebCookie {
                    url: EXTIC_SESSION.into(),
                    set_cookie: "_idp=t1; path=/; secure".into(),
                }],
                ..Snapshot::default()
            },
            false,
        )
        .unwrap();
    identity.invalidate(generation);
    sessions.0.account(profile).web.lock().unwrap().site = Some(cookies::Record::new(
        cookies::Origin::here(cookies::Shell::Web),
        0,
        cookies::RecordState::confirmed_now(),
        vec![WebCookie {
            url: "https://lms.s.isct.ac.jp/2025".into(),
            set_cookie: "MoodleSession=m; Path=/2025; Secure".into(),
        }],
    ));
    sessions
        .0
        .persist(profile, sessions.account_generation(profile))
        .await;
    let saved = crate::ports::SecretVault::load(&vault, "school-session-science")
        .unwrap()
        .unwrap();
    assert!(saved.contains("MoodleSession=m"));
    crate::ports::SecretVault::store(
        &vault,
        "school-session-science",
        &saved.replace("MoodleSession=m", "MoodleSession=x"),
    )
    .unwrap();

    let relaunched = SchoolSessions::new(None, Arc::new(SchoolAuthService::new(vault)));
    relaunched.0.restore(profile).await;
    assert!(relaunched
        .0
        .account(profile)
        .web
        .lock()
        .unwrap()
        .site
        .is_none());
    let identity = &relaunched.0.account(profile).identity;
    let (_, state) = identity.shared().unwrap();
    assert_eq!(state, cookies::RecordState::Invalid);
    assert!(
        identity.snapshot().is_none(),
        "no SSO from an invalid identity"
    );
}

fn landed(pages: &[&str]) -> Harvest {
    Harvest {
        landed: true,
        pages: pages.iter().map(|page| Url::parse(page).unwrap()).collect(),
    }
}

fn away(pages: &[&str]) -> Harvest {
    Harvest {
        landed: false,
        ..landed(pages)
    }
}

const LMS_HOME_PAGE: &str = "https://lms.s.isct.ac.jp/2025/my/";

// Cookies the web handed over in an account generation a barrier has since
// moved past are dropped. Without saved credentials, an identity a page
// accepted is the web's own: Core's reads never get it. On the way to the
// background no identity is taken (all views share Extic's one session
// cookie, which may be half a sign-in), and site cookies only from the views
// on a signed-in page: a view on the sign-in page adds and drops nothing.
#[tokio::test]
async fn web_cookies_reach_core_only_in_their_generation_and_after_an_account_match() {
    let profile = SchoolAuthProfile::Science;
    let store = WebStore::open();
    *store.held.lock().unwrap() = vec![
        web_read("https://isct.ex-tic.com/", "_idp", "web", "isct.ex-tic.com"),
        web_read(
            "https://lms.s.isct.ac.jp/",
            "MoodleSession",
            "m",
            "lms.s.isct.ac.jp",
        ),
    ];
    let sessions = SchoolSessions::new(None, Arc::new(SchoolAuthService::new(NoVault)));
    assert!(sessions.attach_web(store.clone()));
    let stale = sessions.account_generation(profile);
    sessions.reset(false, false).await.unwrap();
    let cookies = cookies::complete(store.held.lock().unwrap().clone());
    sessions
        .0
        .take_web(profile, stale, &cookies, &landed(&[LMS_HOME_PAGE]))
        .await;
    {
        let web = sessions.0.account(profile).web.lock().unwrap();
        assert!(web.site.is_none() && web.identity.is_none());
    }

    sessions
        .harvest(vec![(profile, landed(&[LMS_HOME_PAGE]))])
        .await;
    let account = sessions.0.account(profile);
    assert!(account.identity.current().is_none(), "not Core's identity");
    let (site, identity) = {
        let web = account.web.lock().unwrap();
        (web.site.clone().unwrap(), web.identity.clone().unwrap())
    };
    assert!(matches!(site.state, cookies::RecordState::Confirmed { .. }));
    assert_eq!(site.origin.shell, cookies::Shell::Web);
    assert_eq!(identity.body.account, None);

    // Half a sign-in later: a new Extic value and a guest LMS session, read
    // while the LMS view is on the sign-in page and only the portal is
    // signed in.
    *store.held.lock().unwrap() = vec![
        web_read(
            "https://isct.ex-tic.com/",
            "_idp",
            "half",
            "isct.ex-tic.com",
        ),
        web_read(
            "https://lms.s.isct.ac.jp/",
            "MoodleSession",
            "guest",
            "lms.s.isct.ac.jp",
        ),
    ];
    sessions
        .harvest(vec![(
            profile,
            away(&["https://isct.ex-tic.com/idm/user/portal/"]),
        )])
        .await;
    {
        let web = account.web.lock().unwrap();
        assert_eq!(web.site.as_ref(), Some(&site));
        assert_eq!(web.identity.as_ref(), Some(&identity));
    }
    // With the LMS view on its dashboard, its session is taken, unconfirmed;
    // the identity still is not.
    sessions
        .harvest(vec![(profile, away(&[LMS_HOME_PAGE]))])
        .await;
    let web = account.web.lock().unwrap();
    let site = web.site.as_ref().unwrap();
    assert!(site.body[0].set_cookie.starts_with("MoodleSession=guest"));
    assert_eq!(site.state, cookies::RecordState::Unconfirmed);
    assert_eq!(web.identity.as_ref(), Some(&identity));
    assert!(account.identity.current().is_none());
}

// The web landing signed in with Core's own identity confirms it: Core may
// write it at once, and its generation stays, as when a verification gets
// the same values back.
#[tokio::test]
async fn a_landing_with_the_shared_identity_confirms_it_in_its_generation() {
    let profile = SchoolAuthProfile::Science;
    let store = WebStore::open();
    *store.held.lock().unwrap() = vec![web_read(
        "https://isct.ex-tic.com/",
        "_idp",
        "t1",
        "isct.ex-tic.com",
    )];
    let sessions = SchoolSessions::new(None, Arc::new(SchoolAuthService::new(NoVault)));
    assert!(sessions.attach_web(store));
    sessions.0.restore(profile).await;
    let identity = &sessions.0.account(profile).identity;
    identity.set_configured(true);
    let generation = identity
        .restore(
            Snapshot {
                cookies: vec![WebCookie {
                    url: EXTIC_SESSION.into(),
                    set_cookie: "_idp=t1; Path=/; Secure".into(),
                }],
                ..Snapshot::default()
            },
            false,
        )
        .unwrap();
    assert_eq!(sessions.fresh(profile), None);
    sessions
        .harvest(vec![(profile, landed(&[LMS_HOME_PAGE]))])
        .await;
    assert_eq!(sessions.fresh(profile), Some(generation));
    assert!(sessions
        .0
        .account(profile)
        .web
        .lock()
        .unwrap()
        .identity
        .is_none());
}

// A cold view gets the web's site session and the latest identity before its
// first page, without a verification. Landing on the identity provider's
// sign-in page after that proves the written generation invalid; a write
// whose account generation moved by its turn is dropped.
#[tokio::test]
async fn a_cold_write_carries_the_saved_web_session_and_a_refusal_invalidates_it() {
    let profile = SchoolAuthProfile::Science;
    let store = WebStore::open();
    let sessions = SchoolSessions::new(None, Arc::new(SchoolAuthService::new(NoVault)));
    assert!(sessions.attach_web(store.clone()));
    sessions.0.restore(profile).await;
    let account = sessions.0.account(profile);
    account.identity.set_configured(true);
    let generation = account
        .identity
        .restore(
            Snapshot {
                cookies: vec![WebCookie {
                    url: EXTIC_SESSION.into(),
                    set_cookie: "_idp=t1; Path=/; Secure".into(),
                }],
                ..Snapshot::default()
            },
            false,
        )
        .unwrap();
    account.web.lock().unwrap().site = Some(cookies::Record::new(
        cookies::Origin::here(cookies::Shell::Web),
        sessions.account_generation(profile),
        cookies::RecordState::Unconfirmed,
        vec![WebCookie {
            url: "https://lms.s.isct.ac.jp/2025".into(),
            set_cookie: "MoodleSession=m; Path=/2025; Secure".into(),
        }],
    ));
    let cancel = tokio_util::sync::CancellationToken::new();
    let (mut write, written) = sessions
        .seed_cold(profile, cancel.clone())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(written, ColdWrite::Shared(generation));
    assert_eq!(write.ended().await, Ok(()));
    let lines: Vec<String> = store.writes.lock().unwrap()[0]
        .iter()
        .map(|cookie| cookie.set_cookie.clone())
        .collect();
    assert_eq!(
        lines,
        [
            "MoodleSession=m; Path=/2025; Secure",
            "_idp=t1; Path=/; Secure"
        ]
    );

    sessions.cold_refused(profile, written).await;
    assert!(account.identity.latest(generation).is_none());
    let (_, written) = sessions
        .seed_cold(profile, cancel.clone())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        written,
        ColdWrite::SiteOnly,
        "an invalid identity is never written"
    );

    // Queued behind a write the platform holds, a cold write whose account
    // moved on meanwhile never reaches it.
    let held = WebStore::shut();
    let sessions = SchoolSessions::new(None, Arc::new(SchoolAuthService::new(NoVault)));
    assert!(sessions.attach_web(held.clone()));
    sessions.0.restore(profile).await;
    sessions.0.account(profile).web.lock().unwrap().site = account.web.lock().unwrap().site.clone();
    let (mut first, _) = sessions
        .seed_cold(profile, cancel.clone())
        .await
        .unwrap()
        .unwrap();
    let (mut second, _) = sessions
        .seed_cold(profile, cancel.clone())
        .await
        .unwrap()
        .unwrap();
    let before = sessions.account_generation(profile);
    sessions.reset(false, false).await.unwrap();
    assert_ne!(sessions.account_generation(profile), before);
    held.release();
    assert_eq!(first.ended().await, Ok(()));
    assert_eq!(second.ended().await, Err(WebStop::Stale));
    assert_eq!(held.writes.lock().unwrap().len(), 1);
}

// A cooldown is lifted by nothing (d/wkdrtx): no sign-in starts for it, a
// background read's, a web operation's past the pause, the person's Retry
// or Connect alike, and the account says why and until when, with Retry
// greyed out until then. The ordinary pause after a failure without a verdict still gives
// way to the person's Retry. A relaunch keeps the cooldown.
#[tokio::test]
async fn a_cooldown_stops_every_sign_in_and_survives_a_relaunch() {
    let profile = SchoolAuthProfile::Science;
    let vault = crate::secret_parts::tests::LimitedVault::with_limit(None);
    let sessions = SchoolSessions::new(None, Arc::new(SchoolAuthService::new(vault.clone())));
    sessions.0.restore(profile).await;
    let account = sessions.0.account(profile);
    account.identity.set_configured(true);
    let until = crate::clock::now() + chrono::Duration::minutes(5);
    account
        .identity
        .assume_cooldown(Cooldown::RateLimited { until });
    let generation = sessions.account_generation(profile);
    // Each person's action takes its turn right before it signs in, as a
    // Retry or Connect does; the turn ends with it.
    let person = |connect: bool| {
        let intent = account.identity.begin_connect().intent;
        match connect {
            false => identity::How::Retry {
                account: generation,
                intent,
                credentials: Ok(Some(saved_credentials())),
            },
            true => identity::How::Connect {
                credentials: saved_credentials(),
                account: generation,
                intent,
            },
        }
    };
    for which in 0..4 {
        let how = match which {
            0 => identity::How::Background,
            1 => identity::How::Web { past_pause: true },
            2 => person(false),
            _ => person(true),
        };
        let seen = account.identity.generation();
        let ended = sessions.0.sign_in(profile, seen, how).await;
        assert!(
            matches!(&ended, Err(Ended::Unavailable(problem)) if problem.kind == SchoolSignInProblemKind::RateLimited),
            "{ended:?}"
        );
    }
    assert_eq!(account.identity.sign_ins_started(), 0);
    let shown = sessions.snapshot().profile(profile).clone();
    assert_eq!(shown.state, SchoolSessionState::Unavailable);
    assert_eq!(shown.retry_at, Some(until));
    // Retry stays, greyed out until the cooldown ends.
    assert_eq!(shown.presentation.recovery, [SignInRecovery::Retry]);
    assert!(shown.presentation.retry_waits);
    assert!(matches!(
        sessions.account_facts(profile).sign_in,
        SignInAdmission::Paused { until: at } if at == until
    ));

    sessions.0.persist(profile, generation).await;
    let relaunched = SchoolSessions::new(None, Arc::new(SchoolAuthService::new(vault)));
    relaunched.0.restore(profile).await;
    assert_eq!(
        relaunched.0.account(profile).identity.cooldown_end(),
        Some(until)
    );

    // The ordinary pause, without a cooldown: the person's Retry goes
    // through it (and, offline here, ends without sending anything).
    let sessions = SchoolSessions::new(None, Arc::new(SchoolAuthService::new(NoVault)));
    sessions.0.restore(profile).await;
    let account = sessions.0.account(profile);
    account.identity.set_configured(true);
    let generation = sessions.account_generation(profile);
    let paused = account.identity.generation();
    account.identity.anomaly(paused);
    assert!(account.identity.pause_until().is_some());
    let intent = account.identity.begin_connect().intent;
    let how = identity::How::Retry {
        account: generation,
        intent,
        credentials: Ok(Some(saved_credentials())),
    };
    let _ = sessions.0.sign_in(profile, paused, how).await;
    assert_eq!(account.identity.sign_ins_started(), 1);
}
