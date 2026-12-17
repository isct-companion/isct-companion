use super::*;
use crate::{
    data::DataStore,
    events::CoreEvent,
    lifecycle::SchoolSite,
    net::BoxFuture,
    ports::{EventError, EventSink, SecretError, SecretVault},
    school_auth::SchoolAuthProfile,
    school_auth::SchoolAuthService,
    school_session::{SchoolSessions, WebCookie, WebCookieSeed},
};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex, Weak,
    },
};
use url::Url;
use uuid::Uuid;

#[derive(Default)]
struct EmptyVault;

impl SecretVault for EmptyVault {
    fn store(&self, _account: &str, _secret: &str) -> Result<(), SecretError> {
        Ok(())
    }
    fn load(&self, _account: &str) -> Result<Option<String>, SecretError> {
        Ok(None)
    }
    fn delete(&self, _account: &str) -> Result<(), SecretError> {
        Ok(())
    }
}

#[derive(Default)]
struct Events(Mutex<Vec<CoreEvent>>);

impl EventSink for Events {
    fn emit(&self, event: CoreEvent) -> Result<(), EventError> {
        self.0.lock().unwrap().push(event);
        Ok(())
    }
}

#[derive(Default)]
struct FakeBrowser {
    listener: Mutex<Option<Weak<dyn SchoolBrowserListener>>>,
    commands: Mutex<Vec<BrowserCommand>>,
    current: Mutex<HashMap<BrowserId, Url>>,
    /// Report the next dispatch as sent to a view that no longer exists.
    unavailable: AtomicBool,
    disposed: Mutex<Vec<BrowserId>>,
    /// Every `cover` Core sent.
    covers: Mutex<Vec<(BrowserId, bool)>>,
    /// Every surface Core put in front, `None` for none.
    presented: Mutex<Vec<Option<SchoolWebSurface>>>,
    /// Every set of document-start scripts Core sent (`set_look`).
    looks: Mutex<Vec<Vec<String>>>,
    /// Every view Core asked for with a store of its own, the sites it
    /// stands in for, and what such a store holds.
    apart: Mutex<Vec<(BrowserId, Url, Vec<SchoolSite>)>>,
    /// The engine keeps no second store: it refuses such a view.
    one_store: AtomicBool,
    apart_cookies: Mutex<Vec<crate::school_session::WebCookieRead>>,
}

impl FakeBrowser {
    fn listener(&self) -> Arc<dyn SchoolBrowserListener> {
        self.listener
            .lock()
            .unwrap()
            .as_ref()
            .and_then(Weak::upgrade)
            .unwrap()
    }

    async fn navigation(&self, index: usize) -> BrowserCommand {
        for attempt in 0..6_000 {
            let commands: Vec<_> = self
                .commands
                .lock()
                .unwrap()
                .iter()
                .filter(|command| matches!(command.command, BrowserAction::Navigate(_)))
                .cloned()
                .collect();
            if let Some(command) = commands.get(index) {
                return command.clone();
            }
            settle(attempt).await;
        }
        panic!("navigation {index} was not dispatched");
    }
}

/// Yields first, then sleeps briefly so blocking work (vault reads, SQLite
/// commits) can finish on a loaded machine.
async fn settle(attempt: usize) {
    if attempt < 1_000 {
        tokio::task::yield_now().await;
    } else {
        tokio::time::sleep(std::time::Duration::from_millis(1)).await;
    }
}

impl SchoolBrowser for FakeBrowser {
    fn attach(&self, listener: Weak<dyn SchoolBrowserListener>) -> Result<(), BrowserError> {
        self.listener.lock().unwrap().replace(listener);
        Ok(())
    }

    fn ensure(&self, browser: BrowserId, initial: Url) -> Result<(), BrowserError> {
        self.current.lock().unwrap().insert(browser, initial);
        Ok(())
    }

    fn ensure_apart(
        &self,
        browser: BrowserId,
        initial: Url,
        over: Vec<SchoolSite>,
    ) -> Result<(), BrowserError> {
        if self.one_store.load(Ordering::Relaxed) {
            return Err(BrowserError::Unavailable("No second store.".into()));
        }
        self.apart.lock().unwrap().push((browser, initial, over));
        Ok(())
    }

    fn apart_cookies(
        &self,
        _browser: BrowserId,
    ) -> BrowserFuture<'_, Vec<crate::school_session::WebCookieRead>> {
        let held = self.apart_cookies.lock().unwrap().clone();
        Box::pin(async move { Ok(held) })
    }

    fn dispatch(&self, command: BrowserCommand) -> Result<(), BrowserError> {
        if self.unavailable.swap(false, Ordering::AcqRel) {
            return Err(BrowserError::Unavailable(
                "School view is unavailable.".into(),
            ));
        }
        if let BrowserAction::Navigate(url) = &command.command {
            self.current
                .lock()
                .unwrap()
                .insert(command.browser, url.clone());
        }
        self.commands.lock().unwrap().push(command);
        Ok(())
    }

    fn dispose(&self, browser: BrowserId) -> Result<(), BrowserError> {
        self.current.lock().unwrap().remove(&browser);
        self.disposed.lock().unwrap().push(browser);
        Ok(())
    }

    fn cover(&self, browser: BrowserId, covered: bool) -> Result<(), BrowserError> {
        self.covers.lock().unwrap().push((browser, covered));
        Ok(())
    }

    fn set_look(&self, scripts: Vec<String>) -> Result<(), BrowserError> {
        self.looks.lock().unwrap().push(scripts);
        Ok(())
    }

    fn present(&self, front: Option<SchoolWebSurface>) -> Result<(), BrowserError> {
        self.presented.lock().unwrap().push(front);
        Ok(())
    }

    fn shutdown(&self) -> BrowserFuture<'_, ()> {
        Box::pin(async { Ok(()) })
    }
}

fn engine() -> (
    Arc<SchoolBrowserEngine>,
    Arc<FakeBrowser>,
    Arc<Events>,
    DataStore,
) {
    engine_with_auth(Arc::new(SchoolAuthService::new(EmptyVault)))
}

#[tokio::test]
async fn leaving_kyomu_confirms_once_per_visit() {
    let (engine, _, _, _) = engine();
    let exits = Arc::new(AtomicU64::new(0));
    let calls = exits.clone();
    engine.on_kyomu_left(Arc::new(move || {
        calls.fetch_add(1, Ordering::Relaxed);
    }));
    for (site, expected) in [
        (Some(SchoolSite::ScienceLms), 0),
        (None, 0),
        (Some(SchoolSite::Kyomu), 0),
        (Some(SchoolSite::Kyomu), 0),
        (Some(SchoolSite::ScienceLms), 1),
        (None, 1),
        (Some(SchoolSite::Kyomu), 1),
        (None, 2),
        (None, 2),
    ] {
        match site {
            Some(site) => {
                engine.open(site, "web", SchoolWebEntry::Resume).unwrap();
            }
            None => engine.leave("web").unwrap(),
        }
        assert_eq!(exits.load(Ordering::Relaxed), expected);
    }
    engine.shutdown().await;
}

// Handed-in work shows as open until its course is read again: the page after
// an assignment's edit or confirmation page, or a quiz, says it may have
// changed, once, and a sign-in on the way is not that page.
#[tokio::test]
async fn leaving_a_page_that_hands_work_in_tells_its_activity_once() {
    let (engine, browser, _, _) = engine();
    let (sender, mut left) = tokio::sync::mpsc::unbounded_channel();
    engine.on_hand_in_left(Arc::new(move |activity| {
        let _ = sender.send(activity);
    }));
    let lms = "https://lms.s.isct.ac.jp/2025";
    let url = format!("{lms}/mod/assign/view.php?id=100");
    engine
        .open(
            SchoolSite::ScienceLms,
            "page",
            SchoolWebEntry::Go { url: url.clone() },
        )
        .unwrap();
    let id = *browser.current.lock().unwrap().keys().next().unwrap();
    let pages = [
        (url.clone(), None),
        (format!("{url}&action=editsubmission"), None),
        (format!("{url}&action=submit"), None),
        (format!("{lms}/login/index.php"), None),
        (format!("{url}&action=view"), Some(100)),
        (url.clone(), None),
        (
            format!("{lms}/mod/quiz/attempt.php?attempt=7&cmid=200"),
            None,
        ),
        (
            format!("{lms}/mod/quiz/summary.php?attempt=7&cmid=200"),
            None,
        ),
        (
            format!("{lms}/mod/quiz/review.php?attempt=7&cmid=200"),
            Some(200),
        ),
    ];
    let expected: Vec<u64> = pages.iter().filter_map(|(_, told)| *told).collect();
    for (index, (url, _)) in pages.iter().enumerate() {
        browser.listener().page_loaded(PageLoaded {
            page: PageId {
                browser: id,
                sequence: index as u64 + 1,
            },
            cause: None,
            url: Url::parse(url).unwrap(),
        });
    }
    let mut told = vec![left.recv().await.unwrap(), left.recv().await.unwrap()];
    told.sort_unstable();
    assert_eq!(told, expected);
    engine.shutdown().await;
    assert!(left.try_recv().is_err());
}

// Native WebViews have no headless mode; drive their real Core coordinator
// through page callbacks.
#[tokio::test(start_paused = true)]
async fn assignment_upload_targets_the_edit_page_once_and_rejects_other_destinations() {
    use crate::school_browser::SubmissionFile;
    let (engine, browser, _, store) = engine();
    let files = || {
        vec![SubmissionFile::from_bytes(
            "report.txt".into(),
            b"my report",
        )]
    };
    let messages = || SubmissionMessages {
        waiting: "waiting".into(),
        queued: "queued".into(),
        failed: "failed".into(),
    };
    for invalid in [
        "https://example.com/mod/assign/view.php?id=100",
        "http://lms.s.isct.ac.jp/2025/mod/assign/view.php?id=100",
        "https://lms.s.isct.ac.jp/2025/course/view.php?id=100",
        "https://lms.s.isct.ac.jp/2025/mod/assign/view.php?id=100&id=200",
    ] {
        assert!(engine
            .prepare_submission(invalid, files(), messages())
            .is_err());
    }
    let target = engine
        .prepare_submission(
            "https://lms.s.isct.ac.jp/2025/mod/assign/view.php?id=100",
            files(),
            messages(),
        )
        .unwrap();
    assert_eq!(
        target,
        "https://lms.s.isct.ac.jp/2025/mod/assign/view.php?id=100&action=editsubmission"
    );
    engine
        .open(
            SchoolSite::ScienceLms,
            "web",
            SchoolWebEntry::Go {
                url: target.clone(),
            },
        )
        .unwrap();
    let id = *browser.current.lock().unwrap().keys().next().unwrap();
    // Follow the URL actually sent to the native browser, not a synthetic target.
    assert_eq!(browser.current.lock().unwrap()[&id].as_str(), target);
    engine.navigate(SchoolSite::ScienceLms, &target).unwrap();
    assert_eq!(browser.current.lock().unwrap()[&id].as_str(), target);
    let count_uploads = || {
        browser.commands.lock().unwrap().iter().filter(|command| matches!(&command.command, BrowserAction::Eval(script) if script.contains("__isctAssignmentUpload"))).count()
    };
    let listener = browser.listener();
    for (sequence, url) in [
        (
            1,
            "https://lms.s.isct.ac.jp/2025/mod/assign/view.php?id=200&action=editsubmission",
        ),
        (2, target.as_str()),
        (3, target.as_str()),
    ] {
        listener.page_loaded(PageLoaded {
            page: PageId {
                browser: id,
                sequence,
            },
            cause: None,
            url: Url::parse(url).unwrap(),
        });
        tokio::task::yield_now().await;
        assert_eq!(count_uploads(), if sequence == 1 { 0 } else { 1 });
    }
    // The phone starts with a selection rather than a workspace. Use the
    // real stored local assignment state and the same native load callbacks.
    let update_availability = |accepts: bool| {
        let row = serde_json::json!({
            "id": "a", "sourceUrl": "https://lms.s.isct.ac.jp/2025/mod/assign/view.php?id=100",
            "dueAt": "2025-01-01T00:00:00Z", "acceptsSubmission": accepts
        });
        store
            .write(None, |transaction| {
                transaction
                    .execute(
                        "INSERT INTO assignments (id,value,hash,updated_at,updated_by,rev)
                         VALUES ('a',?1,?2,'2025-01-01T00:00:00Z','seed',1)
                         ON CONFLICT (id) DO UPDATE SET value=excluded.value, hash=excluded.hash, rev=rev+1",
                        rusqlite::params![row.to_string(), accepts.to_string()],
                    )
                    .map_err(crate::data::DataError::from)?;
                Ok::<_, crate::data::DataError>(())
            })
            .unwrap();
    };
    let source = std::env::temp_dir().join(format!("isct-hand-in-{}", Uuid::new_v4()));
    let selection = || vec![(source.clone(), "report.txt".into())];
    let prepare = || engine.prepare_assignment_submission(&store, "a", selection(), messages());
    update_availability(false);
    // This selection does not yet exist: the stale target has to fail before
    // Core even tries to open a file.
    assert!(matches!(
        prepare(),
        Err(SubmissionError::AssignmentUnavailable)
    ));
    std::fs::write(&source, b"my report").unwrap();
    update_availability(true);
    let cancelled = prepare().unwrap();
    engine.cancel_submission(&cancelled.id);
    assert!(!cancelled.dispatched().await);
    let current = prepare().unwrap();
    engine.cancel_submission(&cancelled.id);
    engine
        .navigate(SchoolSite::ScienceLms, &current.url)
        .unwrap();
    for (sequence, url, expected_uploads) in [
        (4, cancelled.url.as_str(), 1),
        (5, target.as_str(), 1),
        (6, current.url.as_str(), 2),
    ] {
        listener.page_loaded(PageLoaded {
            page: PageId {
                browser: id,
                sequence,
            },
            cause: None,
            url: Url::parse(url).unwrap(),
        });
        tokio::task::yield_now().await;
        assert_eq!(count_uploads(), expected_uploads);
    }
    assert!(current.dispatched().await);
    engine.cancel_submission(&current.id);
    assert!(browser
        .commands
        .lock()
        .unwrap()
        .iter()
        .any(|command| matches!(
            &command.command, BrowserAction::Eval(script)
                if script.contains(&format!("{{\"cancelRequest\":\"{}\"}}", current.id))
        )));
    let expired = prepare().unwrap();
    tokio::time::advance(std::time::Duration::from_secs(301)).await;
    assert!(!expired.dispatched().await);
    let before_expired_callback = count_uploads();
    listener.page_loaded(PageLoaded {
        page: PageId {
            browser: id,
            sequence: 7,
        },
        cause: None,
        url: Url::parse(&expired.url).unwrap(),
    });
    tokio::task::yield_now().await;
    assert_eq!(count_uploads(), before_expired_callback);

    let failed = prepare().unwrap();
    engine
        .navigate(SchoolSite::ScienceLms, &failed.url)
        .unwrap();
    browser.unavailable.store(true, Ordering::Release);
    listener.page_loaded(PageLoaded {
        page: PageId {
            browser: id,
            sequence: 8,
        },
        cause: None,
        url: Url::parse(&failed.url).unwrap(),
    });
    assert!(!failed.dispatched().await);
    assert!(!browser.unavailable.load(Ordering::Acquire));
    assert_eq!(std::fs::read(&source).unwrap(), b"my report");
    std::fs::remove_file(source).unwrap();
    engine.shutdown().await;
}

fn engine_with_auth(
    auth: Arc<SchoolAuthService>,
) -> (
    Arc<SchoolBrowserEngine>,
    Arc<FakeBrowser>,
    Arc<Events>,
    DataStore,
) {
    engine_on(auth, FakeBrowser::default())
}

fn engine_on(
    auth: Arc<SchoolAuthService>,
    browser: FakeBrowser,
) -> (
    Arc<SchoolBrowserEngine>,
    Arc<FakeBrowser>,
    Arc<Events>,
    DataStore,
) {
    let path = std::env::temp_dir().join(format!("isct-browser-{}", Uuid::new_v4()));
    let store = DataStore::initialize_dir(path).unwrap().0;
    let browser = Arc::new(browser);
    let events = Arc::new(Events::default());
    // No web cookie port: these protocol cases never seed an identity.
    let sessions = SchoolSessions::new(None, auth);
    let engine = SchoolBrowserEngine::new(sessions, events.clone(), browser.clone()).unwrap();
    (engine, browser, events, store)
}

fn request(
    page: PageId,
    raw: &str,
    main_frame: bool,
    kind: NavigationKind,
    user_gesture: bool,
) -> NavigationRequest {
    NavigationRequest {
        page,
        url: Url::parse(raw).unwrap(),
        main_frame,
        kind,
        user_gesture,
        elsewhere: false,
    }
}

fn window(opener: PageId, raw: &str) -> NewWindowRequest {
    NewWindowRequest {
        opener,
        url: Url::parse(raw).unwrap(),
        kind: NavigationKind::Other,
        user_gesture: true,
        name: Some("picker".into()),
        features: WindowFeatures::default(),
    }
}

fn notices(events: &Events) -> Vec<SchoolWebNotice> {
    events
        .0
        .lock()
        .unwrap()
        .iter()
        .filter_map(|event| match event {
            CoreEvent::SchoolWebNotice { notice, .. } => Some(notice.clone()),
            _ => None,
        })
        .collect()
}

/// Every `school-web-page` the app was told, in order.
fn pages(events: &Events) -> Vec<SchoolWebPage> {
    events
        .0
        .lock()
        .unwrap()
        .iter()
        .filter_map(|event| match event {
            CoreEvent::SchoolWebPage(page) => Some(page.clone()),
            _ => None,
        })
        .collect()
}

async fn url_shown(events: &Events, expected: &str) {
    tokio::time::timeout(std::time::Duration::from_secs(1), async {
        loop {
            if pages(events)
                .iter()
                .any(|page| page.url.as_deref() == Some(expected))
            {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{expected} was not shown"));
}

fn evals(browser: &FakeBrowser) -> usize {
    browser
        .commands
        .lock()
        .unwrap()
        .iter()
        .filter(|command| matches!(command.command, BrowserAction::Eval(_)))
        .count()
}

// Native WebViews have no headless mode; drive their real Core coordinator
// through page callbacks. The rule table is keyed by who the view serves:
// the person browses anything over HTTPS (rich editors need inherited-origin
// frames), and plain HTTP they follow goes to the system browser.
#[tokio::test]
async fn the_rule_table_lets_the_person_browse_and_sends_cleartext_to_the_system_browser() {
    let (engine, browser, events, _) = engine();
    let site = SchoolSite::ScienceLms;
    let official =
        "https://lms.s.isct.ac.jp/2025/mod/assign/view.php?id=100&action=editsubmission#editor";
    engine
        .open(
            site,
            "web",
            SchoolWebEntry::Go {
                url: official.into(),
            },
        )
        .unwrap();
    let id = *browser.current.lock().unwrap().keys().next().unwrap();
    let listener = browser.listener();
    let page = PageId {
        browser: id,
        sequence: 1,
    };
    listener.page_loaded(PageLoaded {
        page,
        cause: None,
        url: Url::parse(official).unwrap(),
    });
    url_shown(&events, official).await;
    engine
        .set_customization(
            site,
            SchoolPageCustomization {
                css: "body{color:red}".into(),
                javascript: "schoolCustomization()".into(),
                styles: Some(true),
            },
        )
        .unwrap();
    // The page shows the person's styles switch, for every shell to render.
    assert_eq!(engine.page(site).styles, Some(true));
    let decide = |raw: &str, main_frame: bool, kind: NavigationKind, gesture: bool| {
        listener.decide_navigation(request(page, raw, main_frame, kind, gesture))
    };
    for main_frame in [false, true] {
        for raw in [
            "about:blank",
            "about:srcdoc",
            "https://docs.google.com/forms/d/test/viewform?entry.1=a%20b#section",
        ] {
            assert_eq!(
                decide(raw, main_frame, NavigationKind::Other, false),
                NavigationDecision::Allow,
                "{raw}"
            );
        }
    }
    assert_eq!(
        decide("data:text/html,frame", false, NavigationKind::Other, false),
        NavigationDecision::Allow
    );
    for (raw, reason) in [
        ("data:text/html,test", DenyReason::Scheme),
        ("javascript:alert(1)", DenyReason::Scheme),
        ("file:///tmp/private", DenyReason::Scheme),
        ("https://user:secret@example.com/", DenyReason::Credentials),
    ] {
        assert_eq!(
            decide(raw, true, NavigationKind::Link, true),
            NavigationDecision::Deny(reason),
            "{raw}"
        );
    }
    // 「緊急時避難場所」: a cleartext PDF link opens in the system browser;
    // nothing relaxes ATS for it.
    let cleartext = "http://www2.gakumu.titech.ac.jp/hinan.pdf";
    assert_eq!(
        decide(cleartext, true, NavigationKind::Link, false),
        NavigationDecision::External(Url::parse(cleartext).unwrap())
    );
    assert_eq!(
        decide(cleartext, false, NavigationKind::Link, true),
        NavigationDecision::Deny(DenyReason::Cleartext)
    );
    assert_eq!(
        listener.new_window(window(page, cleartext)),
        NewWindowDecision::External(Url::parse(cleartext).unwrap())
    );
    // The portal's Gmail tile and Google's sign-in leave for the system
    // browser, where the person is signed in to Google; a frame stays.
    for raw in [
        "https://mail.google.com/a/m.isct.ac.jp",
        "https://accounts.google.com/ServiceLogin?continue=https://mail.google.com/mail/",
    ] {
        let url = Url::parse(raw).unwrap();
        assert_eq!(
            decide(raw, true, NavigationKind::Other, false),
            NavigationDecision::External(url.clone()),
            "{raw}"
        );
        assert_eq!(
            listener.new_window(window(page, raw)),
            NewWindowDecision::External(url),
            "{raw}"
        );
        assert_eq!(
            decide(raw, false, NavigationKind::Other, false),
            NavigationDecision::Allow,
            "{raw}"
        );
    }
    // A link ⌘-clicked or middle-clicked opens in the person's browser, as a
    // browser opens it in a new tab, a school page included; what no browser
    // tab would load stays refused.
    let lms = "https://lms.s.isct.ac.jp/2025/course/view.php?id=1";
    for (raw, main_frame) in [(lms, true), (lms, false), (cleartext, true)] {
        assert_eq!(
            listener.decide_navigation(NavigationRequest {
                elsewhere: true,
                ..request(page, raw, main_frame, NavigationKind::Link, true)
            }),
            NavigationDecision::External(Url::parse(raw).unwrap()),
            "{raw}"
        );
    }
    assert_eq!(
        listener.decide_navigation(NavigationRequest {
            elsewhere: true,
            ..request(
                page,
                "javascript:alert(1)",
                true,
                NavigationKind::Link,
                true
            )
        }),
        NavigationDecision::Deny(DenyReason::Scheme)
    );
    // A script redirect nobody asked for is refused and shown on the page
    // with the address, for Open in browser.
    assert_eq!(
        decide(cleartext, true, NavigationKind::Other, false),
        NavigationDecision::Deny(DenyReason::Cleartext)
    );
    let refused = Some(SchoolWebFailure {
        url: Some(cleartext.into()),
        reason: LoadFailure::Cleartext,
    });
    assert_eq!(engine.page(site).notice, refused);

    // A page outside the school is browsed in the same view, without the
    // school's scripts.
    let external = "https://www.google.com/search?q=linear%20algebra&hl=ja#results";
    let scripts_before = evals(&browser);
    engine.navigate(site, external).unwrap();
    listener.page_loaded(PageLoaded {
        page: PageId {
            browser: id,
            sequence: 2,
        },
        cause: None,
        url: Url::parse(external).unwrap(),
    });
    url_shown(&events, external).await;
    assert_eq!(
        evals(&browser),
        scripts_before,
        "external page received a school script"
    );
    assert_eq!(
        engine.page(site).notice,
        None,
        "Core's navigation clears it"
    );
    // Back and Forward are the engine's own history, as the host reports it.
    listener.history_changed(
        id,
        History {
            back: true,
            forward: true,
        },
    );
    let shown = engine.page(site);
    assert_eq!((shown.back, shown.forward), (true, true));
    assert!(engine.back(site).unwrap());
    assert!(engine.forward(site).unwrap());
    let steps: Vec<_> = browser
        .commands
        .lock()
        .unwrap()
        .iter()
        .filter(|command| {
            command.browser == id
                && matches!(
                    command.command,
                    BrowserAction::GoBack | BrowserAction::GoForward
                )
        })
        .map(|command| command.command.clone())
        .collect();
    assert_eq!(steps, [BrowserAction::GoBack, BrowserAction::GoForward]);
    assert_eq!(
        engine
            .open(site, "web", SchoolWebEntry::Resume)
            .unwrap()
            .url,
        external
    );

    // Back on a school page. The person's CSS went to the views to put in
    // from the start of each document, with the page marked by its site,
    // which is how one CSS kind scopes rules per site.
    listener.page_loaded(PageLoaded {
        page: PageId {
            browser: id,
            sequence: 3,
        },
        cause: None,
        url: Url::parse(official).unwrap(),
    });
    {
        let looks = browser.looks.lock().unwrap();
        let sheets = &looks.last().expect("the looks went to the views")[0];
        assert!(sheets.contains(r#"{"science-lms":["#));
        // In the place of the app's sheet, not over it.
        assert!(sheets.contains("body{color:red}") && !sheets.contains("--isct-brand"));
    }

    // The view moved on to another site's page: that site's styles and
    // switch count there, not the view's own.
    let switch = |on| SchoolPageCustomization {
        styles: Some(on),
        ..Default::default()
    };
    engine
        .set_customization(SchoolSite::Syllabus, switch(false))
        .unwrap();
    let course = "https://syllabus.s.isct.ac.jp/courses?jwc=202602431";
    listener.page_loaded(PageLoaded {
        page: PageId {
            browser: id,
            sequence: 4,
        },
        cause: None,
        url: Url::parse(course).unwrap(),
    });
    url_shown(&events, course).await;
    assert_eq!(engine.page(site).styles, Some(false));
    assert_eq!(engine.styled_site(site), SchoolSite::Syllabus);
    let reloads = navigations(&browser).len();
    engine
        .set_customization(SchoolSite::Syllabus, switch(true))
        .unwrap();
    assert_eq!(navigations(&browser).len(), reloads + 1);

    engine.shutdown().await;
}

async fn kyomu_open() -> (
    Arc<SchoolBrowserEngine>,
    Arc<FakeBrowser>,
    Arc<Events>,
    BrowserId,
) {
    let (engine, browser, events, _) = engine();
    engine
        .open(
            SchoolSite::Kyomu,
            "web",
            SchoolWebEntry::Go {
                url: KYOMU_HOME.into(),
            },
        )
        .unwrap();
    let id = *browser.current.lock().unwrap().keys().next().unwrap();
    browser.listener().page_loaded(PageLoaded {
        page: PageId {
            browser: id,
            sequence: 2,
        },
        cause: None,
        url: Url::parse(KYOMU_HOME).unwrap(),
    });
    url_shown(&events, KYOMU_HOME).await;
    (engine, browser, events, id)
}

/// A web cookie store that takes everything: these cases are about when Core
/// recovers a page, and no password exists to send.
struct AnyWebStore;

impl WebCookieSeed for AnyWebStore {
    fn write(&self, _cookies: Vec<WebCookie>) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }
    fn clear(&self) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }
}

/// A web cookie store whose calls wait at a gate: open by default, closed
/// for a platform that is slow or never answers.
struct GatedWebStore {
    gate: tokio::sync::watch::Sender<bool>,
    writes: AtomicU64,
}

impl GatedWebStore {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            gate: tokio::sync::watch::channel(true).0,
            writes: AtomicU64::new(0),
        })
    }

    /// Waits until the platform has been handed `count` writes.
    async fn handed(&self, count: u64) {
        for attempt in 0..6_000 {
            if self.writes.load(Ordering::SeqCst) >= count {
                return;
            }
            settle(attempt).await;
        }
        panic!("write {count} did not reach the platform");
    }
}

impl WebCookieSeed for GatedWebStore {
    fn write(&self, _cookies: Vec<WebCookie>) -> BoxFuture<'_, Result<(), String>> {
        self.writes.fetch_add(1, Ordering::SeqCst);
        let mut gate = self.gate.subscribe();
        Box::pin(async move {
            let _ = gate.wait_for(|open| *open).await;
            Ok(())
        })
    }
    fn clear(&self) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }
}

fn verified_sessions(store: Arc<GatedWebStore>) -> SchoolSessions {
    let sessions = SchoolSessions::new(None, Arc::new(SchoolAuthService::new(EmptyVault)));
    assert!(sessions.attach_web(store));
    sessions.assume_verified(
        SchoolAuthProfile::Science,
        crate::school_session::Snapshot {
            cookies: vec![WebCookie {
                url: "https://isct.ex-tic.com/auth/session".into(),
                set_cookie: "_idp=a; Path=/; Secure".into(),
            }],
        },
    );
    sessions
}

fn navigations(browser: &FakeBrowser) -> Vec<Url> {
    browser
        .commands
        .lock()
        .unwrap()
        .iter()
        .filter_map(|command| match &command.command {
            BrowserAction::Navigate(url) => Some(url.clone()),
            _ => None,
        })
        .collect()
}

// The platform never answers the App link's cookie write: the page opens all
// the same once the write is given up, never a blank view, and Core's exit
// (the browser engine, then the sessions that own the queue) has a bound.
#[tokio::test(start_paused = true)]
async fn a_native_write_that_never_answers_blocks_neither_the_page_nor_core_exit() {
    const HOME: &str = "https://lms.s.isct.ac.jp/2025/my/";
    let store = GatedWebStore::new();
    store.gate.send_replace(false);
    let sessions = verified_sessions(store.clone());
    let browser = Arc::new(FakeBrowser::default());
    let engine = SchoolBrowserEngine::new(
        sessions.clone(),
        Arc::new(Events::default()),
        browser.clone(),
    )
    .unwrap();

    engine
        .open(
            SchoolSite::ScienceLms,
            "web",
            SchoolWebEntry::Go { url: HOME.into() },
        )
        .unwrap();
    store.handed(1).await;
    assert!(navigations(&browser).is_empty());
    tokio::time::sleep(crate::school_session::WEB_STORE_LIMIT).await;
    assert_eq!(
        browser.navigation(0).await.command,
        BrowserAction::Navigate(Url::parse(HOME).unwrap())
    );
    assert!(browser.covers.lock().unwrap().is_empty());

    tokio::time::timeout(std::time::Duration::from_secs(60), async {
        engine.shutdown().await;
        sessions.shutdown().await;
    })
    .await
    .expect("shutdown must not wait for the platform's answer");
}

/// Lets the engine's own tasks run as far as they can.
async fn drain() {
    for _ in 0..2_000 {
        tokio::task::yield_now().await;
    }
}

/// Waits for the view to have been covered `times` times and for the last
/// recovery to have ended: the view given back, or its panel saying what the
/// recovery left (a sign-in page that still asks), which covers the view until
/// another page arrives (`hhdakh`).
async fn recovered(
    browser: &FakeBrowser,
    engine: &SchoolBrowserEngine,
    site: SchoolSite,
    times: usize,
) {
    for attempt in 0..6_000 {
        let covers = browser.covers.lock().unwrap().clone();
        let count = |wanted: bool| covers.iter().filter(|(_, c)| *c == wanted).count();
        let ended = count(false) == times
            || (count(false) + 1 == times
                && matches!(
                    engine.page(site).access,
                    Some(SchoolWebAccess::Problem { .. })
                ));
        if count(true) == times && ended {
            return;
        }
        settle(attempt).await;
    }
    panic!(
        "expected {times} recoveries, got {:?}",
        browser.covers.lock().unwrap()
    );
}

// A browser opens a page and deals with a sign-in only when the page asks for
// one. An App link shows its page uncovered. A page landing on the sign-in
// page recovers by itself once; a page that keeps coming back cannot keep
// sending the password, and only the person's own action allows another. The
// person's own sign-out, Back and unsigned entry stay on the page, with the
// manual button still there. A recovery the page did not take leaves its panel
// over the view until the person signs in manually. The sign-in by hand is the
// one on the page itself, as the engine has no second store for it.
#[tokio::test]
async fn a_sign_in_page_recovers_once_until_the_person_acts_and_never_after_they_left() {
    use crate::school_session::{Hold, SchoolSignInProblem, SchoolSignInProblemKind};
    const SITE: SchoolSite = SchoolSite::ScienceLms;
    const HOME: &str = "https://lms.s.isct.ac.jp/2025/my/";
    const COURSE: &str = "https://lms.s.isct.ac.jp/2025/course/view.php?id=1";
    const SIGN_IN: &str = "https://isct.ex-tic.com/auth/session";
    let sessions = SchoolSessions::new(None, Arc::new(SchoolAuthService::new(EmptyVault)));
    assert!(sessions.attach_web(Arc::new(AnyWebStore)));
    let configured = || sessions.assume_configured(SchoolAuthProfile::Science);
    configured();
    let browser = Arc::new(FakeBrowser::default());
    browser.one_store.store(true, Ordering::Relaxed);
    let engine = SchoolBrowserEngine::new(
        sessions.clone(),
        Arc::new(Events::default()),
        browser.clone(),
    )
    .unwrap();
    let open = |url: &str| SchoolWebEntry::Go { url: url.into() };

    engine.open(SITE, "web", open(HOME)).unwrap();
    browser.navigation(0).await;
    assert!(browser.covers.lock().unwrap().is_empty());
    let id = *browser.current.lock().unwrap().keys().next().unwrap();
    let listener = browser.listener();
    let sequence = AtomicU64::new(1);
    let page = || PageId {
        browser: id,
        sequence: sequence.load(Ordering::Relaxed),
    };
    // Page reports reach Core in order but not at once: a case drains before
    // it asks for a navigation that comes after one.
    let land = |raw: &str| {
        listener.page_loaded(PageLoaded {
            page: PageId {
                browser: id,
                sequence: sequence.fetch_add(1, Ordering::Relaxed) + 1,
            },
            cause: None,
            url: Url::parse(raw).unwrap(),
        });
    };
    let ask = |raw: &str, kind: NavigationKind, gesture: bool| {
        assert_eq!(
            listener.decide_navigation(request(page(), raw, true, kind, gesture)),
            NavigationDecision::Allow
        );
    };
    land(HOME);
    drain().await;

    land(SIGN_IN);
    recovered(&browser, &engine, SITE, 1).await;
    // The panel over a sign-in page that still asks gives way to "Sign in
    // manually": the page is the person's, with the account card's button.
    assert!(matches!(
        engine.page(SITE).access,
        Some(SchoolWebAccess::Problem {
            problem: SchoolWebProblem::StillSignIn,
            ..
        })
    ));
    assert!(engine.cancel_sign_in(SITE).unwrap());
    assert_eq!(browser.covers.lock().unwrap().last(), Some(&(id, false)));
    assert_eq!(engine.page(SITE).access, None);
    assert!(
        !engine.cancel_sign_in(SITE).unwrap(),
        "nothing left to dismiss"
    );
    configured();
    land(SIGN_IN);
    drain().await;
    recovered(&browser, &engine, SITE, 1).await;
    assert!(engine.page(SITE).sign_in, "the manual way out stays");

    ask(COURSE, NavigationKind::Link, true);
    land(SIGN_IN);
    recovered(&browser, &engine, SITE, 2).await;
    configured();

    ask(
        "https://lms.s.isct.ac.jp/2025/login/logout.php",
        NavigationKind::FormSubmit,
        true,
    );
    land(SIGN_IN);
    drain().await;
    recovered(&browser, &engine, SITE, 2).await;
    assert!(engine.page(SITE).sign_in);
    assert!(engine.reload(SITE).unwrap());
    recovered(&browser, &engine, SITE, 3).await;
    configured();

    land(HOME);
    drain().await;
    ask(COURSE, NavigationKind::Link, true);
    ask(HOME, NavigationKind::BackForward, false);
    land(SIGN_IN);
    drain().await;
    recovered(&browser, &engine, SITE, 3).await;

    // Reload opens where the person's link was going, and what they asked
    // for wins over the last page when that link never arrived.
    land(HOME);
    drain().await;
    ask(COURSE, NavigationKind::Link, true);
    assert!(engine.reload(SITE).unwrap());
    assert_eq!(
        browser.commands.lock().unwrap().last().unwrap().command,
        BrowserAction::Navigate(Url::parse(COURSE).unwrap())
    );

    engine.open(SITE, "web", SchoolWebEntry::Unsigned).unwrap();
    land(SIGN_IN);
    drain().await;
    recovered(&browser, &engine, SITE, 3).await;

    // An App link recovers only once its page asked: it stays uncovered until
    // then, and an earlier hold does not outlast the link.
    engine.open(SITE, "web", open(COURSE)).unwrap();
    drain().await;
    recovered(&browser, &engine, SITE, 3).await;
    land(SIGN_IN);
    recovered(&browser, &engine, SITE, 4).await;

    // While sign-ins are paused, a Back onto a sign-in page says so. Once the
    // person signs in manually, the next page of their sign-in stays theirs.
    sessions.assume_hold(
        SchoolAuthProfile::Science,
        Hold {
            until: crate::clock::now() + chrono::Duration::minutes(5),
            problem: SchoolSignInProblem {
                kind: SchoolSignInProblemKind::Network,
                message: String::new(),
            },
        },
    );
    configured();
    land(HOME);
    drain().await;
    ask(HOME, NavigationKind::BackForward, false);
    land(SIGN_IN);
    drain().await;
    assert!(matches!(
        engine.page(SITE).access,
        Some(SchoolWebAccess::Problem {
            problem: SchoolWebProblem::Unreachable,
            ..
        })
    ));
    assert!(engine.cancel_sign_in(SITE).unwrap());
    land("https://isct.ex-tic.com/auth/session/second_factor");
    drain().await;
    assert_eq!(engine.page(SITE).access, None);
    assert_eq!(browser.covers.lock().unwrap().last(), Some(&(id, false)));
}

/// The provider's session in a store the person signed in in.
fn signed_in() -> crate::school_session::WebCookieRead {
    crate::school_session::WebCookieRead {
        name: "_exgen_idp_session".into(),
        value: "signed-in".into(),
        domain: "isct.ex-tic.com".into(),
        path: "/".into(),
        secure: true,
        http_only: true,
        same_site: None,
        expires: None,
    }
}

/// A school browser with a sign-in page in front, for signing in by hand.
struct ByHand {
    sessions: SchoolSessions,
    store: Arc<GatedWebStore>,
    engine: Arc<SchoolBrowserEngine>,
    browser: Arc<FakeBrowser>,
    sequence: AtomicU64,
}

impl ByHand {
    const COURSE: &'static str = "https://lms.s.isct.ac.jp/2025/course/view.php?id=7";
    const SIGN_IN: &'static str = "https://isct.ex-tic.com/auth/session";
    const PORTAL: &'static str = "https://isct.ex-tic.com/idm/user/portal/";

    fn new() -> Self {
        let sessions = SchoolSessions::new(None, Arc::new(SchoolAuthService::new(EmptyVault)));
        let store = GatedWebStore::new();
        assert!(sessions.attach_web(store.clone()));
        let browser = Arc::new(FakeBrowser::default());
        let engine = SchoolBrowserEngine::new(
            sessions.clone(),
            Arc::new(Events::default()),
            browser.clone(),
        )
        .unwrap();
        Self {
            sessions,
            store,
            engine,
            browser,
            sequence: AtomicU64::new(1),
        }
    }

    fn go(&self, site: SchoolSite, url: &str) {
        self.engine
            .open(site, "web", SchoolWebEntry::Go { url: url.into() })
            .unwrap();
    }

    fn resident(&self, site: SchoolSite) -> Option<BrowserId> {
        let current = self.browser.current.lock().unwrap();
        current.keys().find(|id| id.site == site).copied()
    }

    async fn land(&self, id: BrowserId, raw: &str) {
        self.browser.listener().page_loaded(PageLoaded {
            page: PageId {
                browser: id,
                sequence: self.sequence.fetch_add(1, Ordering::Relaxed) + 1,
            },
            cause: None,
            url: Url::parse(raw).unwrap(),
        });
        drain().await;
    }

    /// The sign-ins opened so far; the last is the one in front.
    async fn opened(&self, count: usize) -> BrowserId {
        for attempt in 0..6_000 {
            let opened = self.browser.apart.lock().unwrap().clone();
            if opened.len() >= count {
                assert_eq!(opened.len(), count);
                return opened[count - 1].0;
            }
            settle(attempt).await;
        }
        panic!("sign-in {count} did not open");
    }

    async fn until(&self, what: &str, holds: impl Fn(&Self) -> bool) {
        for attempt in 0..6_000 {
            if holds(self) {
                return;
            }
            settle(attempt).await;
        }
        panic!("{what}");
    }
}

// Without a saved account the LMS page asks for a sign-in: the person signs in
// in a view with a store of its own, shown for both sites of the account.
// Going to the portal and back leaves what they typed, and opens no page that
// could take their sign-in over. A store the school did not sign in is not
// taken; one it did becomes the account's identity, is written for the LMS
// view, and the page they went to last opens under the panel before the
// sign-in and its store go.
#[tokio::test]
async fn a_sign_in_by_hand_runs_apart_and_opens_the_page_asked_for_last() {
    const OTHER: &str = "https://lms.s.isct.ac.jp/2025/course/view.php?id=8";
    let (lms, portal) = (SchoolSite::ScienceLms, SchoolSite::SciencePortal);
    let web = ByHand::new();
    web.go(lms, ByHand::COURSE);
    web.browser.navigation(0).await;
    let view = web.resident(lms).unwrap();
    web.land(view, ByHand::SIGN_IN).await;
    let hand = web.opened(1).await;
    {
        let apart = web.browser.apart.lock().unwrap();
        let (_, start, over) = &apart[0];
        assert_eq!(start.as_str(), ByHand::PORTAL);
        assert_eq!(over, &[portal, lms]);
    }
    web.land(hand, ByHand::SIGN_IN).await;
    let page = web.engine.page(lms);
    assert!(page.by_hand && page.back && !page.sign_in);
    assert_eq!(
        (page.url.as_deref(), page.access),
        (Some(ByHand::SIGN_IN), None)
    );

    web.go(portal, ByHand::PORTAL);
    drain().await;
    assert!(web.engine.page(portal).by_hand);
    assert_eq!(web.resident(portal), None);
    web.go(lms, OTHER);
    drain().await;
    assert_eq!(navigations(&web.browser).len(), 1);
    assert_eq!(web.browser.apart.lock().unwrap().len(), 1);

    web.land(hand, ByHand::PORTAL).await;
    web.until("the view did not come back", |web| {
        web.browser
            .covers
            .lock()
            .unwrap()
            .ends_with(&[(hand, true), (hand, false)])
    })
    .await;
    assert!(web.engine.page(lms).by_hand);
    assert_eq!(web.store.writes.load(Ordering::SeqCst), 0);

    web.browser.apart_cookies.lock().unwrap().push(signed_in());
    web.land(hand, ByHand::PORTAL).await;
    assert_eq!(
        web.browser.navigation(1).await.command,
        BrowserAction::Navigate(Url::parse(OTHER).unwrap())
    );
    assert!(
        web.store.writes.load(Ordering::SeqCst) >= 1,
        "the identity is written first"
    );
    assert_eq!(
        web.engine.page(lms).access,
        Some(SchoolWebAccess::SigningIn)
    );
    assert!(web.browser.disposed.lock().unwrap().is_empty());
    web.land(view, OTHER).await;
    web.until("the sign-in did not go", |web| {
        *web.browser.disposed.lock().unwrap() == [hand]
    })
    .await;
    let page = web.engine.page(lms);
    assert!(!page.by_hand);
    assert_eq!((page.url.as_deref(), page.access), (Some(OTHER), None));
    web.engine.shutdown().await;
}

// The person leaves the sign-in by Back, by Cancel or because its view went
// away: the panel says the page needs one, and "Sign in manually" opens a new
// one, never the old. So it does over another site of the account they went
// to meanwhile, which has no page yet. Resetting the school websites ends it.
#[tokio::test]
async fn leaving_a_sign_in_by_hand_brings_its_panel_back() {
    let lms = SchoolSite::ScienceLms;
    let web = ByHand::new();
    web.go(lms, ByHand::COURSE);
    web.browser.navigation(0).await;
    let view = web.resident(lms).unwrap();
    web.land(view, ByHand::SIGN_IN).await;
    let waits = |web: &ByHand| {
        matches!(
            web.engine.page(lms).access,
            Some(SchoolWebAccess::Problem {
                problem: SchoolWebProblem::StillSignIn,
                ..
            })
        )
    };
    let leave: [&dyn Fn(BrowserId); 3] = [
        &|_| assert!(web.engine.back(lms).unwrap()),
        &|_| assert!(web.engine.close_popup(lms).unwrap()),
        &|id| web.browser.listener().closed(id),
    ];
    for (count, leave) in leave.into_iter().enumerate() {
        let hand = web.opened(count + 1).await;
        assert!(!web.engine.cancel_sign_in(lms).unwrap());
        leave(hand);
        assert!(!web.engine.page(lms).by_hand);
        assert!(waits(&web));
        assert_eq!(
            web.browser.covers.lock().unwrap().last(),
            Some(&(view, true))
        );
        assert!(web.engine.cancel_sign_in(lms).unwrap());
    }
    web.opened(4).await;

    let portal = SchoolSite::SciencePortal;
    web.go(portal, ByHand::PORTAL);
    drain().await;
    assert!(web.engine.close_popup(portal).unwrap());
    assert!(web.engine.page(portal).access.is_some());
    assert!(web.engine.cancel_sign_in(portal).unwrap());
    web.opened(5).await;
    assert!(web.engine.page(portal).by_hand);

    web.sessions.reset(true, false).await.unwrap();
    assert!(!web.engine.page(portal).by_hand);
    assert_eq!(web.browser.disposed.lock().unwrap().len(), 6);
    web.engine.shutdown().await;
}

// An App OTP setup has the person sign in apart from the portal too, with no
// saved account on offer and no step of the setup meanwhile: Back within the
// sign-in keeps the setup, and once the portal opened signed in under the
// panel the setup's page opens on screen and is inspected. The portal has a
// session of its own to make first: the provider's hand-off pages on the way
// are no arrival, and the page it then answers with has `?continue`. Leaving
// the sign-in
// ends the setup, as going to another site from it does, and stopping the
// setup ends the sign-in.
#[tokio::test]
async fn an_otp_setup_goes_on_once_the_person_signed_in_apart() {
    const SETTINGS: &str = "https://isct.ex-tic.com/idm/user/mfa_setting/";
    let portal = SchoolSite::SciencePortal;
    let web = ByHand::new();
    web.sessions.assume_configured(SchoolAuthProfile::Science);
    let setup = || SchoolWebEntry::OtpSetup {
        username: "student".into(),
    };
    let stage = |web: &ByHand| web.engine.page(portal).otp.map(|otp| otp.stage);
    let inspections = |web: &ByHand| {
        let commands = web.browser.commands.lock().unwrap();
        let eval =
            |command: &&BrowserCommand| matches!(command.command, BrowserAction::EvalOtp { .. });
        commands.iter().filter(eval).count()
    };

    web.engine.open(portal, "settings", setup()).unwrap();
    let view = web.browser.navigation(0).await.browser;
    web.land(view, ByHand::SIGN_IN).await;
    let hand = web.opened(1).await;
    let page = web.engine.page(portal);
    assert!(!page.by_hand && !page.sign_in, "one line, the setup's");
    assert_eq!(stage(&web), Some(SchoolOtpStage::SignIn));
    web.browser.listener().history_changed(
        hand,
        History {
            back: true,
            forward: false,
        },
    );
    assert!(web.engine.back(portal).unwrap());
    assert_eq!(stage(&web), Some(SchoolOtpStage::SignIn));

    web.browser.apart_cookies.lock().unwrap().push(signed_in());
    web.land(hand, ByHand::PORTAL).await;
    web.browser.navigation(1).await;
    for hop in [
        "https://isct.ex-tic.com/auth/saml2/a/assertions/b",
        "https://isct.ex-tic.com/idm/user/login/saml2/sso/user-isct",
    ] {
        web.land(view, hop).await;
        assert!(web.browser.disposed.lock().unwrap().is_empty());
        assert_eq!(navigations(&web.browser).len(), 2);
    }
    web.land(view, &format!("{}?continue", ByHand::PORTAL))
        .await;
    assert_eq!(
        web.browser.navigation(2).await.command,
        BrowserAction::Navigate(Url::parse(SETTINGS).unwrap())
    );
    assert_eq!(*web.browser.disposed.lock().unwrap(), [hand]);
    assert_eq!(inspections(&web), 0);
    web.land(view, &format!("{SETTINGS}?continue")).await;
    assert_eq!(inspections(&web), 1);
    assert_eq!(stage(&web), Some(SchoolOtpStage::Checking));

    web.engine.open(portal, "settings", setup()).unwrap();
    web.browser.navigation(3).await;
    web.land(view, ByHand::SIGN_IN).await;
    web.opened(2).await;
    assert!(web.engine.back(portal).unwrap());
    assert_eq!(stage(&web), Some(SchoolOtpStage::Incomplete));
    assert!(web.engine.page(portal).access.is_some());

    web.engine.open(portal, "settings", setup()).unwrap();
    web.browser.navigation(4).await;
    web.land(view, ByHand::SIGN_IN).await;
    let hand = web.opened(3).await;
    let id = web.engine.page(portal).otp.unwrap().id;
    let stop = web.engine.school_otp_intent(id, SchoolOtpIntent::Stop);
    assert!(stop.unwrap());
    assert_eq!(stage(&web), None);
    assert_eq!(web.browser.disposed.lock().unwrap().last(), Some(&hand));
    assert!(web.engine.page(portal).access.is_some());

    web.engine.open(portal, "settings", setup()).unwrap();
    web.browser.navigation(5).await;
    web.land(view, ByHand::SIGN_IN).await;
    web.opened(4).await;
    web.go(SchoolSite::ScienceLms, ByHand::COURSE);
    assert!(web.engine.page(SchoolSite::ScienceLms).by_hand);
    assert_eq!(stage(&web), Some(SchoolOtpStage::Incomplete));
    web.engine.shutdown().await;
}

// What a removal did is read on the settings page, wherever the school's form
// ended, before a new setup is asked for.
#[tokio::test]
async fn an_otp_setup_reads_what_a_removal_did_on_the_settings_page() {
    const SETTINGS: &str = "https://isct.ex-tic.com/idm/user/mfa_setting/";
    let portal = SchoolSite::SciencePortal;
    let web = ByHand::new();
    let setup = SchoolWebEntry::OtpSetup {
        username: "student".into(),
    };
    web.engine.open(portal, "settings", setup).unwrap();
    let view = web.browser.navigation(0).await.browser;
    let answer = async |count: usize, reply: &str| {
        let evals = |web: &ByHand| {
            let commands = web.browser.commands.lock().unwrap();
            let eval = commands
                .iter()
                .filter_map(|command| match &command.command {
                    BrowserAction::EvalOtp { page, .. } => Some((*page, command.action)),
                    _ => None,
                });
            eval.collect::<Vec<_>>()
        };
        web.until("no script ran", |web| evals(web).len() == count)
            .await;
        let (page, action) = evals(&web)[count - 1];
        let listener = web.browser.listener();
        listener.otp_script_result(page, action, Some(reply.into()));
        drain().await;
    };
    let goes_to = async |count: usize, url: &str| {
        let sent = web.browser.navigation(count).await.command;
        assert_eq!(sent, BrowserAction::Navigate(Url::parse(url).unwrap()));
    };

    web.land(view, SETTINGS).await;
    answer(
        1,
        r#"{"kind":"settings","owner":"student","registered":true}"#,
    )
    .await;
    answer(2, r#"{"kind":"sent"}"#).await;
    web.land(view, "https://isct.ex-tic.com/idm/user/totp_setting/del")
        .await;
    goes_to(1, SETTINGS).await;
    web.land(view, SETTINGS).await;
    answer(
        3,
        r#"{"kind":"settings","owner":"student","registered":false}"#,
    )
    .await;
    goes_to(2, "https://isct.ex-tic.com/idm/user/totp_setting/add").await;
    let stage = web.engine.page(portal).otp.unwrap().stage;
    assert_eq!(stage, SchoolOtpStage::SettingUp);
    web.engine.shutdown().await;
}

// With a saved account, "Sign in manually" over a stopped recovery opens the
// sign-in apart with the saved account still on offer, and Reload takes that
// offer: the view goes and the resident page recovers by itself again.
#[tokio::test]
async fn the_saved_account_can_take_over_a_sign_in_by_hand() {
    let lms = SchoolSite::ScienceLms;
    let web = ByHand::new();
    web.sessions.assume_configured(SchoolAuthProfile::Science);
    web.go(lms, ByHand::COURSE);
    web.browser.navigation(0).await;
    let view = web.resident(lms).unwrap();
    web.land(view, ByHand::SIGN_IN).await;
    recovered(&web.browser, &web.engine, lms, 1).await;
    web.sessions.assume_configured(SchoolAuthProfile::Science);
    assert!(web.engine.cancel_sign_in(lms).unwrap());
    let hand = web.opened(1).await;
    let page = web.engine.page(lms);
    assert!(page.by_hand && page.sign_in);
    assert_eq!(page.access, None);

    assert!(web.engine.reload(lms).unwrap());
    assert_eq!(*web.browser.disposed.lock().unwrap(), [hand]);
    recovered(&web.browser, &web.engine, lms, 2).await;
    assert!(!web.engine.page(lms).by_hand);
    web.engine.shutdown().await;
}

// The school refused the recovery of a page, and the person then signed the
// account in again in Settings. Back on the page, the new identity opens it:
// the person is not asked to sign in by hand. That identity gets one recovery
// too, however often the page asks again.
#[tokio::test]
async fn a_newer_identity_recovers_a_page_whose_recovery_was_used() {
    let lms = SchoolSite::ScienceLms;
    let web = ByHand::new();
    web.sessions.assume_configured(SchoolAuthProfile::Science);
    web.go(lms, ByHand::COURSE);
    web.browser.navigation(0).await;
    let view = web.resident(lms).unwrap();
    web.land(view, ByHand::SIGN_IN).await;
    recovered(&web.browser, &web.engine, lms, 1).await;
    web.engine.leave("web").unwrap();

    web.sessions.assume_verified(
        SchoolAuthProfile::Science,
        crate::school_session::Snapshot {
            cookies: vec![WebCookie {
                url: ByHand::SIGN_IN.into(),
                set_cookie: "_idp=b; Path=/; Secure".into(),
            }],
        },
    );
    let sent = navigations(&web.browser).len();
    web.engine.open(lms, "web", SchoolWebEntry::Resume).unwrap();
    web.until("the page did not open again", |web| {
        navigations(&web.browser).len() > sent
    })
    .await;
    assert_eq!(
        navigations(&web.browser).last().unwrap().as_str(),
        ByHand::COURSE
    );
    assert!(!web.engine.page(lms).by_hand);

    web.land(view, ByHand::SIGN_IN).await;
    web.until("the recovery did not end", |web| {
        !matches!(
            web.engine.page(lms).access,
            Some(SchoolWebAccess::SigningIn)
        )
    })
    .await;
    web.sessions.assume_configured(SchoolAuthProfile::Science);
    let sent = navigations(&web.browser).len();
    web.land(view, ByHand::SIGN_IN).await;
    assert_eq!(navigations(&web.browser).len(), sent);
    web.engine.shutdown().await;
}

// TSUBAME's ended session lands on its own sign-in page, not the identity
// provider's: the app goes through TSUBAME's entry page, which signs in with
// the account, and comes back to the page the person wanted. It does so once,
// and not after the person's own sign-out.
#[tokio::test]
async fn a_site_on_its_own_sign_in_page_enters_through_its_entry_and_returns() {
    const SITE: SchoolSite = SchoolSite::Tsubame;
    const GROUP: &str = "https://portal.t4.gsic.titech.ac.jp/ptl/tsubamegroup/1/detail";
    const TOP: &str = "https://portal.t4.gsic.titech.ac.jp/ptl/top";
    const SIGNED_OUT: &str = "https://portal.t4.gsic.titech.ac.jp/ptl/;jsessionid=3D4C172B";
    const GET_ACCESS: &str = "https://portal.nap.gsic.titech.ac.jp/portal.pl";
    let entry = SITE.start_url();
    let sessions = SchoolSessions::new(None, Arc::new(SchoolAuthService::new(EmptyVault)));
    assert!(sessions.attach_web(Arc::new(AnyWebStore)));
    sessions.assume_verified(
        SchoolAuthProfile::TokyoTech,
        crate::school_session::Snapshot {
            cookies: vec![WebCookie {
                url: "https://portal.nap.gsic.titech.ac.jp/".into(),
                set_cookie: "GASESSION=a; Path=/; Secure".into(),
            }],
        },
    );
    let browser = Arc::new(FakeBrowser::default());
    let engine =
        SchoolBrowserEngine::new(sessions, Arc::new(Events::default()), browser.clone()).unwrap();
    let opened = |count: usize| {
        let browser = browser.clone();
        async move {
            browser.navigation(count - 1).await;
            drain().await;
            let urls: Vec<String> = navigations(&browser).iter().map(Url::to_string).collect();
            assert_eq!(urls.len(), count, "{urls:?}");
            urls.last().unwrap().clone()
        }
    };
    engine
        .open(SITE, "web", SchoolWebEntry::Go { url: GROUP.into() })
        .unwrap();
    assert_eq!(opened(1).await, GROUP);
    let id = *browser.current.lock().unwrap().keys().next().unwrap();
    let listener = browser.listener();
    let sequence = AtomicU64::new(1);
    let page = || PageId {
        browser: id,
        sequence: sequence.load(Ordering::Relaxed),
    };
    let land = |raw: &str| {
        sequence.fetch_add(1, Ordering::Relaxed);
        listener.page_loaded(PageLoaded {
            page: page(),
            cause: None,
            url: Url::parse(raw).unwrap(),
        });
    };

    // An App link: through the entry, and back to the link's page.
    land(SIGNED_OUT);
    assert_eq!(opened(2).await, entry);
    land(TOP);
    assert_eq!(opened(3).await, GROUP);
    land(GROUP);
    recovered(&browser, &engine, SITE, 1).await;
    assert_eq!(engine.page(SITE).access, None);

    // The session ended while browsing, and the identity provider asks too:
    // the identity is written first, as for any recovery.
    assert_eq!(
        listener.decide_navigation(request(page(), TOP, true, NavigationKind::Link, true)),
        NavigationDecision::Allow
    );
    land(SIGNED_OUT);
    assert_eq!(opened(4).await, TOP);
    land(SIGNED_OUT);
    assert_eq!(opened(5).await, entry);
    land(TOP);
    assert_eq!(opened(6).await, TOP);
    land(TOP);
    recovered(&browser, &engine, SITE, 2).await;

    // Still signed out after the entry: said once, not tried again.
    engine
        .open(SITE, "web", SchoolWebEntry::Go { url: GROUP.into() })
        .unwrap();
    assert_eq!(opened(7).await, GROUP);
    land(SIGNED_OUT);
    assert_eq!(opened(8).await, entry);
    land(SIGNED_OUT);
    recovered(&browser, &engine, SITE, 3).await;
    assert!(matches!(
        engine.page(SITE).access,
        Some(SchoolWebAccess::Problem {
            problem: SchoolWebProblem::StillSignIn,
            time: None,
            ..
        })
    ));
    land(SIGNED_OUT);
    assert_eq!(opened(8).await, entry);

    // Signing out is the person's: the page it ends on stays.
    land(GROUP);
    drain().await;
    assert_eq!(
        listener.decide_navigation(request(
            page(),
            "https://portal.t4.gsic.titech.ac.jp/ptl/logout",
            true,
            NavigationKind::FormSubmit,
            true
        )),
        NavigationDecision::Allow
    );
    land(SIGNED_OUT);
    assert_eq!(opened(8).await, entry);
    assert!(engine.page(SITE).sign_in, "the manual way out stays");

    // The entry asks the identity provider: the identity is written, and the
    // link's page opened again, as for any page that lands there.
    engine
        .open(SITE, "web", SchoolWebEntry::Go { url: GROUP.into() })
        .unwrap();
    assert_eq!(opened(9).await, GROUP);
    land(SIGNED_OUT);
    assert_eq!(opened(10).await, entry);
    land(GET_ACCESS);
    assert_eq!(opened(11).await, GROUP);
    land(GROUP);
    recovered(&browser, &engine, SITE, 4).await;
    assert_eq!(engine.page(SITE).access, None);
}

// The app reopens the 教務Web page it was left on, next to the portal. Only
// the account's identity is written to the web view, and 教務Web makes its own
// session on its entry page alone: the page sends the view to the portal's
// menu, which is where that trip ends. The app goes through the entry and
// comes back, instead of waiting for a page that never follows. The portal's
// own view, opened meanwhile, rests on the same menu.
#[tokio::test]
async fn kyomu_sent_to_the_portal_menu_enters_through_its_entry_and_returns() {
    const STUDENT: &str = "https://kyomu0.gakumu.titech.ac.jp/Titech/Student/";
    const MENU: &str =
        "https://portal.nap.gsic.titech.ac.jp/GetAccess/ResourceList?ReturnUrl=%2fTitech%2fStudent%2f";
    const SIGN_IN: &str = "https://portal.nap.gsic.titech.ac.jp/portal.pl";
    let sessions = SchoolSessions::new(None, Arc::new(SchoolAuthService::new(EmptyVault)));
    assert!(sessions.attach_web(Arc::new(AnyWebStore)));
    sessions.assume_verified(
        SchoolAuthProfile::TokyoTech,
        crate::school_session::Snapshot {
            cookies: vec![WebCookie {
                url: "https://portal.nap.gsic.titech.ac.jp/".into(),
                set_cookie: "GASESSION=a; Path=/; Secure".into(),
            }],
        },
    );
    let browser = Arc::new(FakeBrowser::default());
    let engine =
        SchoolBrowserEngine::new(sessions, Arc::new(Events::default()), browser.clone()).unwrap();
    let opened = |site: SchoolSite, count: usize| {
        let browser = browser.clone();
        async move {
            let urls = || -> Vec<String> {
                let commands = browser.commands.lock().unwrap();
                let of_site = commands.iter().filter(|sent| sent.browser.site == site);
                of_site
                    .filter_map(|sent| match &sent.command {
                        BrowserAction::Navigate(url) => Some(url.to_string()),
                        _ => None,
                    })
                    .collect()
            };
            for attempt in 0..6_000 {
                if urls().len() >= count {
                    break;
                }
                settle(attempt).await;
            }
            drain().await;
            let urls = urls();
            assert_eq!(urls.len(), count, "{site:?} {urls:?}");
            urls.last().unwrap().clone()
        }
    };
    let sequence = AtomicU64::new(1);
    let land = |site: SchoolSite, raw: &str| {
        let id = *browser
            .current
            .lock()
            .unwrap()
            .keys()
            .find(|id| id.site == site)
            .unwrap();
        browser.listener().page_loaded(PageLoaded {
            page: PageId {
                browser: id,
                sequence: sequence.fetch_add(1, Ordering::Relaxed) + 1,
            },
            cause: None,
            url: Url::parse(raw).unwrap(),
        });
    };
    let go = |site: SchoolSite, url: &str| {
        engine.open(site, "web", SchoolWebEntry::Go { url: url.into() })
    };
    let (kyomu, portal) = (SchoolSite::Kyomu, SchoolSite::TokyoPortal);

    go(kyomu, STUDENT).unwrap();
    assert_eq!(opened(kyomu, 1).await, STUDENT);
    go(portal, portal.start_url()).unwrap();
    assert_eq!(opened(portal, 1).await, portal.start_url());
    land(kyomu, SIGN_IN);
    land(portal, SIGN_IN);
    assert_eq!(opened(kyomu, 2).await, STUDENT);
    assert_eq!(opened(portal, 2).await, portal.start_url());
    land(portal, portal.start_url());
    land(kyomu, MENU);
    assert_eq!(opened(kyomu, 3).await, kyomu.start_url());
    land(kyomu, STUDENT);
    assert_eq!(opened(kyomu, 4).await, STUDENT);
    land(kyomu, STUDENT);
    recovered(&browser, &engine, kyomu, 2).await;
    assert_eq!(opened(portal, 2).await, portal.start_url());
    assert_eq!(engine.page(kyomu).access, None);

    // The entry ends on the menu too: said, and not waited for.
    go(kyomu, STUDENT).unwrap();
    assert_eq!(opened(kyomu, 5).await, STUDENT);
    land(kyomu, MENU);
    assert_eq!(opened(kyomu, 6).await, kyomu.start_url());
    land(kyomu, MENU);
    recovered(&browser, &engine, kyomu, 3).await;
    assert!(matches!(
        engine.page(kyomu).access,
        Some(SchoolWebAccess::Problem {
            problem: SchoolWebProblem::StillSignIn,
            time: None,
            ..
        })
    ));

    // The menu by itself is a page like any other, in any view: the person's
    // own visit to it starts nothing.
    land(kyomu, STUDENT);
    land(kyomu, portal.start_url());
    drain().await;
    assert_eq!(opened(kyomu, 6).await, kyomu.start_url());
    assert_eq!(engine.page(kyomu).access, None);
}

const KYOMU_HOME: &str = "https://kyomu0.gakumu.titech.ac.jp/Titech/Default.aspx";

/// How many popups the page on screen had, each time that changed.
fn popups_open(events: &Events) -> Vec<usize> {
    let mut open: Vec<usize> = Vec::new();
    for page in pages(events) {
        if open.last() != Some(&page.popups) {
            open.push(page.popups);
        }
    }
    open
}

fn urls(events: &Events) -> Vec<String> {
    pages(events)
        .into_iter()
        .filter_map(|page| page.url)
        .collect()
}

// 教務Web's showDialog opens a named window whose page posts back through
// `opener` and closes itself: the popup must be a real child of its opener,
// front of the toolbar while open, and gone with everything it opened.
#[tokio::test]
async fn a_popup_is_a_child_of_its_opener_and_closes_with_what_it_opened() {
    let (engine, browser, events, id) = kyomu_open().await;
    let site = SchoolSite::Kyomu;
    let listener = browser.listener();
    let opener = PageId {
        browser: id,
        sequence: 2,
    };
    let picker = "https://kyomu0.gakumu.titech.ac.jp/Titech/Student/picker.aspx";
    let styles = |on| SchoolPageCustomization {
        styles: Some(on),
        ..Default::default()
    };
    engine.set_customization(site, styles(true)).unwrap();
    let NewWindowDecision::Popup(popup) = listener.new_window(window(opener, picker)) else {
        panic!("the picker did not get a window");
    };
    assert_eq!(popup.site, site);
    assert_ne!(popup, id);
    assert!(listener.can_present_ui(popup));
    assert!(!listener.can_present_ui(id));
    listener.page_loaded(PageLoaded {
        page: PageId {
            browser: popup,
            sequence: 1,
        },
        cause: None,
        url: Url::parse(picker).unwrap(),
    });
    url_shown(&events, picker).await;
    // A late report of an older page, and the opener's own postback behind
    // the popup, leave the address on the popup.
    for (sequence, path) in [(1, "stale.aspx"), (3, "postback.aspx")] {
        listener.page_loaded(PageLoaded {
            page: PageId {
                browser: id,
                sequence,
            },
            cause: None,
            url: Url::parse(&format!(
                "https://kyomu0.gakumu.titech.ac.jp/Titech/Student/{path}"
            ))
            .unwrap(),
        });
    }
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
    assert_eq!(urls(&events).last().map(String::as_str), Some(picker));
    // A popup opened from the popup nests under it; the toolbar acts on it.
    let page = PageId {
        browser: popup,
        sequence: 1,
    };
    let NewWindowDecision::Popup(nested) = listener.new_window(window(page, "about:blank")) else {
        panic!("window.open('') did not get a window");
    };
    assert_eq!(popups_open(&events), [0, 1, 2]);
    // Turning the styles off reloads the page in front; setting the same
    // again does not.
    let reloads = || navigations(&browser).len();
    let looks = || browser.looks.lock().unwrap().clone();
    let before = reloads();
    let sent = looks().len();
    engine.set_customization(site, styles(true)).unwrap();
    assert_eq!(reloads(), before);
    assert_eq!(looks().len(), sent);
    engine.set_customization(site, styles(false)).unwrap();
    assert_eq!(reloads(), before + 1);
    // The pages from now on take no look, before the reload shows one.
    assert_eq!(looks().last(), Some(&Vec::new()));
    assert!(browser.commands.lock().unwrap().iter().any(|command| {
        command.browser == nested && matches!(command.command, BrowserAction::Navigate(_))
    }));
    // window.close() in the picker closes it and the window it opened.
    listener.closed(popup);
    assert!(!listener.can_present_ui(nested));
    assert!(listener.can_present_ui(id));
    assert_eq!(*browser.disposed.lock().unwrap(), [nested]);
    assert_eq!(popups_open(&events), [0, 1, 2, 0]);
    assert!(urls(&events).last().unwrap().ends_with("postback.aspx"));
    assert_eq!(
        listener.decide_navigation(request(page, picker, true, NavigationKind::Link, true)),
        NavigationDecision::Deny(DenyReason::Closed)
    );
    // A page cannot open windows without bound; the app's close button
    // closes the frontmost.
    let mut opened = Vec::new();
    while let NewWindowDecision::Popup(popup) = listener.new_window(window(opener, picker)) {
        opened.push(popup);
    }
    assert_eq!(opened.len(), 8);
    assert_eq!(
        listener.new_window(window(opener, picker)),
        NewWindowDecision::Deny(DenyReason::TooManyPopups)
    );
    assert!(engine.close_popup(site).unwrap());
    assert_eq!(browser.disposed.lock().unwrap().last(), opened.last());
    // Closing the view takes its popups with it.
    listener.closed(id);
    assert!(!engine.close_popup(site).unwrap());
    assert_eq!(
        listener.new_window(window(opener, picker)),
        NewWindowDecision::Deny(DenyReason::Closed)
    );
    engine.shutdown().await;
}

// An LMS file link opens a popup whose only load becomes a download. A file
// that is saved leaves the popup empty forever, so Core closes it; a file
// shown in place, or a popup that already showed a page, stays.
#[tokio::test]
async fn a_popup_left_empty_by_a_saved_download_closes() {
    let (engine, browser, events, id) = kyomu_open().await;
    let listener = browser.listener();
    let opener = PageId {
        browser: id,
        sequence: 2,
    };
    let file = "https://kyomu0.gakumu.titech.ac.jp/Titech/Student/file.aspx";
    let popup = || match listener.new_window(window(opener, file)) {
        NewWindowDecision::Popup(popup) => popup,
        other => panic!("no popup: {other:?}"),
    };
    let became = |popup: BrowserId, had_page: bool, disposition: DownloadDisposition| {
        listener.became_download(BecameDownload {
            page: PageId {
                browser: popup,
                sequence: u64::from(had_page),
            },
            had_page,
            disposition,
        })
    };
    let empty_saved = popup();
    became(empty_saved, false, DownloadDisposition::Saved);
    assert_eq!(*browser.disposed.lock().unwrap(), [empty_saved]);
    assert_eq!(popups_open(&events), [0, 1, 0]);
    assert_eq!(
        listener.decide_navigation(request(
            PageId {
                browser: empty_saved,
                sequence: 0,
            },
            file,
            true,
            NavigationKind::Other,
            false,
        )),
        NavigationDecision::Deny(DenyReason::Closed)
    );

    let empty_shown = popup();
    became(empty_shown, false, DownloadDisposition::Shown);
    let with_page = popup();
    became(with_page, true, DownloadDisposition::Saved);
    // The opener's own downloads never close it.
    became(id, false, DownloadDisposition::Saved);
    assert_eq!(*browser.disposed.lock().unwrap(), [empty_saved]);
    assert_eq!(popups_open(&events), [0, 1, 0, 1, 2]);
    assert!(engine.close_popup(SchoolSite::Kyomu).unwrap());
    assert!(engine.close_popup(SchoolSite::Kyomu).unwrap());
    engine.shutdown().await;
}

// Moodle opens a submitted file in a new window (`target=_blank`), and the
// file is shown there with no history behind it. The window covers the LMS
// view on every surface that shows it, so Back has to close it and an app
// link has to land in the view itself. A surface coming back finds the view
// as it left it, window included, unless another surface showed it meanwhile.
#[tokio::test]
async fn a_file_window_gives_way_to_back_and_to_app_links() {
    let (engine, browser, events, _) = engine();
    let site = SchoolSite::ScienceLms;
    let reader = "reader-1";
    let activity = "https://lms.s.isct.ac.jp/2025/mod/assign/view.php?id=131802";
    engine
        .open(
            site,
            reader,
            SchoolWebEntry::Go {
                url: activity.into(),
            },
        )
        .unwrap();
    let id = *browser.current.lock().unwrap().keys().next().unwrap();
    let listener = browser.listener();
    let opener = PageId {
        browser: id,
        sequence: 1,
    };
    listener.page_loaded(PageLoaded {
        page: opener,
        cause: None,
        url: Url::parse(activity).unwrap(),
    });
    url_shown(&events, activity).await;
    let steps = || {
        browser
            .commands
            .lock()
            .unwrap()
            .iter()
            .filter(|command| {
                matches!(
                    command.command,
                    BrowserAction::GoBack | BrowserAction::GoForward
                )
            })
            .count()
    };
    let navigations = || {
        browser
            .commands
            .lock()
            .unwrap()
            .iter()
            .filter(|command| matches!(command.command, BrowserAction::Navigate(_)))
            .count()
    };
    // The view's first page has nowhere to go, and the app sends nothing.
    listener.history_changed(id, History::default());
    let page = engine.page(site);
    assert_eq!((page.back, page.forward), (false, false));
    assert!(!engine.back(site).unwrap());
    assert!(!engine.forward(site).unwrap());
    assert_eq!(steps(), 0);

    let file = "https://lms.s.isct.ac.jp/2025/pluginfile.php/9/assignsubmission_file/submission_files/4/report.pdf?forcedownload=1";
    let open_file = || {
        let NewWindowDecision::Popup(popup) = listener.new_window(window(opener, file)) else {
            panic!("the file link did not get a window");
        };
        listener.history_changed(popup, History::default());
        listener.became_download(BecameDownload {
            page: PageId {
                browser: popup,
                sequence: 0,
            },
            had_page: false,
            disposition: DownloadDisposition::Shown,
        });
        listener.page_loaded(PageLoaded {
            page: PageId {
                browser: popup,
                sequence: 1,
            },
            cause: None,
            url: Url::parse(file).unwrap(),
        });
        popup
    };
    let popup = open_file();
    url_shown(&events, file).await;
    let page = engine.page(site);
    assert_eq!(
        (page.popups, page.back, page.forward),
        (1, true, false),
        "Back closes the file window"
    );
    assert!(engine.back(site).unwrap());
    assert_eq!(steps(), 0);
    assert_eq!(*browser.disposed.lock().unwrap(), [popup]);
    let page = pages(&events).pop().unwrap();
    assert_eq!(
        (page.url.as_deref(), page.popups),
        (Some(activity), 0),
        "the activity is in front again"
    );

    // Back on a popup with history steps through it instead.
    let popup = open_file();
    listener.history_changed(
        popup,
        History {
            back: true,
            forward: false,
        },
    );
    assert!(engine.back(site).unwrap());
    assert_eq!(
        browser.commands.lock().unwrap().last().unwrap().browser,
        popup
    );
    assert_eq!(browser.disposed.lock().unwrap().len(), 1);

    // The reader coming back keeps the window, even though the view under
    // it has moved on (a confirmation covered the reader, or the person
    // looked at Today).
    let elsewhere = "https://lms.s.isct.ac.jp/2025/my/";
    listener.page_loaded(PageLoaded {
        page: PageId {
            browser: id,
            sequence: 2,
        },
        cause: None,
        url: Url::parse(elsewhere).unwrap(),
    });
    engine.leave(reader).unwrap();
    assert_eq!(
        listener.new_window(window(opener, file)),
        NewWindowDecision::Deny(DenyReason::Background)
    );
    let before = navigations();
    engine
        .open(
            site,
            reader,
            SchoolWebEntry::Return {
                url: activity.into(),
            },
        )
        .unwrap();
    assert_eq!(engine.page(site).popups, 1);
    assert_eq!(navigations(), before);

    // Web showed the view in between, as it was; the reader then goes back
    // to its own activity.
    engine.leave(reader).unwrap();
    engine.open(site, "web", SchoolWebEntry::Resume).unwrap();
    assert_eq!(engine.page(site).popups, 1);
    engine.leave(reader).unwrap();
    assert_eq!(
        browser
            .presented
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .as_ref()
            .unwrap()
            .id,
        "web"
    );
    engine.leave("web").unwrap();
    engine
        .open(
            site,
            reader,
            SchoolWebEntry::Return {
                url: activity.into(),
            },
        )
        .unwrap();
    assert_eq!(engine.page(site).popups, 0);
    assert_eq!(browser.disposed.lock().unwrap().last(), Some(&popup));
    assert_eq!(
        browser.commands.lock().unwrap().last().unwrap().command,
        BrowserAction::Navigate(Url::parse(activity).unwrap())
    );

    // An app link, even to the page already under the window, closes it
    // and opens its page again: the entry decides, never the address the
    // view shows (approach/school-web-front-page).
    let popup = open_file();
    let before = navigations();
    engine
        .open(
            site,
            "web",
            SchoolWebEntry::Go {
                url: activity.into(),
            },
        )
        .unwrap();
    assert_eq!(engine.page(site).popups, 0);
    assert_eq!(browser.disposed.lock().unwrap().last(), Some(&popup));
    assert_eq!(navigations(), before + 1);
    assert_eq!(
        browser.commands.lock().unwrap().last().unwrap().command,
        BrowserAction::Navigate(Url::parse(activity).unwrap())
    );
    engine.shutdown().await;
}

// R2: a person's new POST always goes through; only the engine sending an
// old form again is stopped. 教務Web pages, paging included, are postbacks.
#[tokio::test]
async fn a_form_the_engine_would_send_again_is_never_resubmitted() {
    let (engine, browser, events, id) = kyomu_open().await;
    let listener = browser.listener();
    let page = PageId {
        browser: id,
        sequence: 2,
    };
    let result = "https://kyomu0.gakumu.titech.ac.jp/Titech/Student/result.aspx";
    let post = |kind: NavigationKind, main_frame: bool| {
        listener.decide_navigation(request(
            page,
            &format!("{result}#top"),
            main_frame,
            kind,
            false,
        ))
    };
    assert_eq!(
        post(NavigationKind::FormSubmit, true),
        NavigationDecision::Allow
    );
    // A page's own reload of the postback result (the picker's
    // `opener.location.reload()`) opens the page again with GET. The App's
    // Reload never gets here: it always opens the last page with a GET.
    assert_eq!(
        post(
            NavigationKind::FormResubmit {
                from_history: false
            },
            true
        ),
        NavigationDecision::Deny(DenyReason::Resubmission)
    );
    assert_eq!(
        browser.commands.lock().unwrap().last().unwrap().command,
        BrowserAction::Navigate(Url::parse(result).unwrap())
    );
    assert_eq!(
        notices(&events),
        [SchoolWebNotice::Reopened { url: result.into() }]
    );
    // Back or Forward onto it steps past the entry instead.
    assert_eq!(
        post(NavigationKind::FormResubmit { from_history: true }, true),
        NavigationDecision::SkipEntry
    );
    assert_eq!(
        post(NavigationKind::FormResubmit { from_history: true }, false),
        NavigationDecision::Deny(DenyReason::Resubmission)
    );
    engine.shutdown().await;
}

// Extic keeps one session per account, holding where a finished sign-in
// returns to, and whatever view loads last takes it over. So each view and
// popup opens its own page when the person has signed in, wherever the school
// sent it: the page it was going to, the one it was on, or its site's start
// page. Core's own navigation is accepted wherever it ends, so nothing loops.
#[tokio::test]
async fn a_finished_sign_in_opens_each_views_own_page() {
    const COURSE: &str = "https://lms.s.isct.ac.jp/2025/course/view.php?id=7";
    const OTHER: &str = "https://lms.s.isct.ac.jp/2025/course/view.php?id=8";
    const LMS_LOGIN: &str = "https://lms.s.isct.ac.jp/2025/login/index.php";
    const FILE: &str = "https://lms.s.isct.ac.jp/2025/pluginfile.php/1/a.pdf";
    const HAND_OFF: &str = "https://isct.ex-tic.com/auth/saml2/lms/assertions";
    const PASSWORD: &str = "https://isct.ex-tic.com/auth/session";
    const CODE: &str = "https://isct.ex-tic.com/auth/session/second_factor";
    const PORTAL: &str = "https://isct.ex-tic.com/idm/user/portal/";
    let (engine, browser, _, _) = engine();
    let sequence = AtomicU64::new(1);
    let page = |id: BrowserId| PageId {
        browser: id,
        sequence: sequence.load(Ordering::Relaxed),
    };
    let land = async |id: BrowserId, raw: &str| {
        sequence.fetch_add(1, Ordering::Relaxed);
        browser.listener().page_loaded(PageLoaded {
            page: page(id),
            cause: None,
            url: Url::parse(raw).unwrap(),
        });
        drain().await;
    };
    let asks = |id: BrowserId, raw: &str, kind: NavigationKind| {
        assert_eq!(
            browser
                .listener()
                .decide_navigation(request(page(id), raw, true, kind, true)),
            NavigationDecision::Allow
        );
    };
    let open = |site: SchoolSite, raw: &str| {
        engine
            .open(site, "web", SchoolWebEntry::Go { url: raw.into() })
            .unwrap();
        let current = browser.current.lock().unwrap();
        *current.keys().find(|id| id.site == site).unwrap()
    };
    // The forms, then the script that carries the finished sign-in on.
    let sign_in = async |id: BrowserId, landing: &str| {
        for form in [PASSWORD, CODE] {
            land(id, form).await;
            asks(id, form, NavigationKind::FormSubmit);
        }
        asks(id, landing, NavigationKind::Other);
        land(id, landing).await;
    };
    let sent = || -> Vec<String> { navigations(&browser).iter().map(Url::to_string).collect() };

    // An App link, sent to the portal view's page or to another LMS page.
    let lms = open(SchoolSite::ScienceLms, COURSE);
    sign_in(lms, PORTAL).await;
    assert_eq!(sent(), [COURSE]);
    // Where Core's own navigation ends is accepted.
    land(lms, PORTAL).await;
    assert_eq!(sent().len(), 1);
    let lms = open(SchoolSite::ScienceLms, COURSE);
    let mut count = sent().len();
    let mut opened = || {
        let urls = sent()[count..].to_vec();
        count += urls.len();
        urls
    };
    sign_in(lms, OTHER).await;
    assert_eq!(opened(), [COURSE]);
    land(lms, COURSE).await;

    // A page the person went to, through the redirects WebKit reports as the
    // same link; one the school returns to needs no second load.
    for url in [OTHER, HAND_OFF, PASSWORD] {
        asks(lms, url, NavigationKind::Link);
    }
    sign_in(lms, OTHER).await;
    assert_eq!(opened(), [""; 0]);

    // A site's own login link and a form come back to the page they were on,
    // and so does a page left for a file.
    for (url, kind) in [
        (LMS_LOGIN, NavigationKind::Link),
        (COURSE, NavigationKind::FormSubmit),
    ] {
        asks(lms, url, kind);
        sign_in(lms, PORTAL).await;
        assert_eq!(opened(), [OTHER]);
        land(lms, OTHER).await;
    }
    asks(lms, FILE, NavigationKind::Link);
    browser.listener().became_download(BecameDownload {
        page: page(lms),
        had_page: true,
        disposition: DownloadDisposition::Saved,
    });
    drain().await;
    engine.reload(SchoolSite::ScienceLms).unwrap();
    assert_eq!(opened(), [OTHER]);
    land(lms, OTHER).await;

    // A popup is a view like any other.
    let NewWindowDecision::Popup(popup) = browser.listener().new_window(window(page(lms), COURSE))
    else {
        panic!("the popup did not open");
    };
    asks(popup, COURSE, NavigationKind::Unknown);
    sign_in(popup, PORTAL).await;
    assert_eq!(opened(), [COURSE]);

    // The portal view comes back too, but a link through the identity
    // provider, whose end Core does not know, ends where it ends.
    let portal = open(SchoolSite::SciencePortal, PORTAL);
    opened();
    sign_in(portal, COURSE).await;
    assert_eq!(opened(), [PORTAL]);
    land(portal, PORTAL).await;
    asks(portal, HAND_OFF, NavigationKind::Link);
    sign_in(portal, COURSE).await;
    assert_eq!(opened(), [""; 0]);
    engine.shutdown().await;
}

// 「教育計算機システム」 off VPN: WebKit stays on the old page and says
// nothing, so the failure has to reach the app as a fact it can show.
#[tokio::test]
async fn a_failed_load_the_person_sees_becomes_a_notice() {
    let (engine, browser, events, id) = kyomu_open().await;
    let site = SchoolSite::Kyomu;
    let listener = browser.listener();
    let campus = "https://vlmgr-42.edu2024.gsic.titech.ac.jp/idm/upc/";
    let failed = |browser: BrowserId, sequence: u64, reason: LoadFailure| {
        listener.load_failed(LoadFailed {
            page: PageId { browser, sequence },
            cause: None,
            url: Some(Url::parse(campus).unwrap()),
            reason,
            message: "The request timed out.".into(),
        })
    };
    let notice = || engine.page(site).notice;
    let shown = |reason: LoadFailure| {
        Some(SchoolWebFailure {
            url: Some(campus.into()),
            reason,
        })
    };
    failed(id, 3, LoadFailure::Cancelled);
    assert_eq!(notice(), None);
    failed(id, 4, LoadFailure::Unreachable);
    assert_eq!(notice(), shown(LoadFailure::Unreachable));
    assert_eq!(
        pages(&events).last().unwrap().notice,
        shown(LoadFailure::Unreachable),
        "the surface on screen is told"
    );
    // Failing again replaces it; a late report of an older failure does not.
    failed(id, 5, LoadFailure::HostNotFound);
    failed(id, 4, LoadFailure::Offline);
    assert_eq!(notice(), shown(LoadFailure::HostNotFound));

    // It belongs to the page that failed: a popup over the view shows its
    // own, and the view's is in front again once the popup closes.
    let opener = PageId {
        browser: id,
        sequence: 2,
    };
    let NewWindowDecision::Popup(popup) = listener.new_window(window(opener, campus)) else {
        panic!("no popup");
    };
    assert_eq!(notice(), None);
    failed(popup, 1, LoadFailure::Offline);
    assert_eq!(notice(), shown(LoadFailure::Offline));
    listener.closed(popup);
    assert_eq!(notice(), shown(LoadFailure::HostNotFound));

    // Another surface showing the view finds it too.
    engine.leave_screen().unwrap();
    engine
        .open(site, "reader-1", SchoolWebEntry::Resume)
        .unwrap();
    assert_eq!(notice(), shown(LoadFailure::HostNotFound));

    // A later page of the view clears it.
    listener.page_loaded(PageLoaded {
        page: PageId {
            browser: id,
            sequence: 6,
        },
        cause: None,
        url: Url::parse(KYOMU_HOME).unwrap(),
    });
    tokio::time::timeout(std::time::Duration::from_secs(1), async {
        while notice().is_some() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the later page did not clear the failure");
    // So does Core sending the view somewhere (Retry), and the view closing.
    failed(id, 7, LoadFailure::Unreachable);
    assert!(engine.navigate(site, campus).unwrap());
    assert_eq!(notice(), None);
    // Retry keeps the reader's claim: its leave still takes the view away.
    engine.leave("reader-1").unwrap();
    assert_eq!(browser.presented.lock().unwrap().last(), Some(&None));
    assert!(!engine.navigate(site, campus).unwrap());
    engine
        .open(site, "reader-1", SchoolWebEntry::Resume)
        .unwrap();
    failed(id, 8, LoadFailure::Offline);
    assert_eq!(notice(), shown(LoadFailure::Offline));
    listener.closed(id);
    assert_eq!(notice(), None);

    engine.shutdown().await;
}

// A view the platform reports unavailable, or that closed, is replaced by a
// new generation of the site's view next time instead of kept as a zombie.
#[tokio::test]
async fn a_closed_or_unavailable_view_is_replaced_by_a_new_generation() {
    let (engine, browser, _, _) = engine();
    engine
        .open(SchoolSite::Kyomu, "web", SchoolWebEntry::Resume)
        .unwrap();
    browser.unavailable.store(true, Ordering::Release);
    assert!(engine.navigate(SchoolSite::Kyomu, KYOMU_HOME).is_err());
    assert!(engine.navigate(SchoolSite::Kyomu, KYOMU_HOME).unwrap());
    let first = browser.navigation(0).await;
    let ensured: Vec<_> = browser.current.lock().unwrap().keys().copied().collect();
    assert_eq!(
        ensured.len(),
        2,
        "the second navigation must create a new view"
    );
    assert!(ensured.contains(&first.browser));

    browser.listener().closed(first.browser);
    assert!(engine.navigate(SchoolSite::Kyomu, KYOMU_HOME).unwrap());
    let second = browser.navigation(1).await;
    assert_eq!(second.browser.site, first.browser.site);
    assert!(second.browser.generation > first.browser.generation);
    engine.shutdown().await;
}

#[tokio::test]
async fn a_panic_while_state_was_locked_does_not_stop_the_engine() {
    let (engine, browser, _, _) = engine();
    let listener = browser.listener();
    // Poison the engine state from a panicking native callback thread.
    let poisoned = std::thread::spawn({
        let engine = engine.clone();
        move || engine.poison_state_for_test()
    })
    .join();
    assert!(poisoned.is_err());
    assert_eq!(engine.page(SchoolSite::Kyomu).url, None);
    engine
        .open(SchoolSite::Kyomu, "web", SchoolWebEntry::Resume)
        .unwrap();
    assert!(engine
        .navigate(
            SchoolSite::Kyomu,
            "https://kyomu0.gakumu.titech.ac.jp/Titech/Default.aspx"
        )
        .unwrap());
    let navigation = browser.navigation(0).await;
    listener.page_loaded(PageLoaded {
        page: PageId {
            browser: navigation.browser,
            sequence: 1,
        },
        cause: None,
        url: Url::parse("https://kyomu0.gakumu.titech.ac.jp/Titech/Default.aspx").unwrap(),
    });
    engine.shutdown().await;
}

/// A wall clock the case moves by hand, for the engine's time away.
#[derive(Clone)]
struct HandClock(Arc<Mutex<chrono::DateTime<chrono::Utc>>>);

impl HandClock {
    fn new() -> Self {
        Self(Arc::new(Mutex::new(crate::clock::now())))
    }

    fn pass(&self, by: std::time::Duration) {
        *self.0.lock().unwrap() += chrono::TimeDelta::from_std(by).unwrap();
    }

    fn engine(
        &self,
        sessions: SchoolSessions,
        browser: Arc<FakeBrowser>,
    ) -> Arc<SchoolBrowserEngine> {
        let now = self.0.clone();
        SchoolBrowserEngine::with_clock(
            sessions,
            Arc::new(Events::default()),
            browser,
            Arc::new(move || *now.lock().unwrap()),
        )
        .unwrap()
    }
}

// The school may end a session while its page is out of the person's sight.
// A page back in sight after REFRESH_AFTER_AWAY, with the app (the shells'
// Foreground/Background) or with its site (a surface's `open` after
// `leave`), is opened again as the app's Reload opens it, so an
// ended session shows on return and recovers there, not when the person
// sends a form. A shorter absence, a clock set back, or an entry that opens
// a page anyway opens nothing more.
#[tokio::test]
async fn a_page_back_in_sight_after_time_away_is_opened_again() {
    use super::engine::REFRESH_AFTER_AWAY;
    const SITE: SchoolSite = SchoolSite::ScienceLms;
    const HOME: &str = "https://lms.s.isct.ac.jp/2025/my/";
    const COURSE: &str = "https://lms.s.isct.ac.jp/2025/course/view.php?id=1";
    let clock = HandClock::new();
    let browser = Arc::new(FakeBrowser::default());
    let engine = clock.engine(
        SchoolSessions::new(None, Arc::new(SchoolAuthService::new(EmptyVault))),
        browser.clone(),
    );
    let second = std::time::Duration::from_secs(1);
    engine
        .open(SITE, "web", SchoolWebEntry::Go { url: HOME.into() })
        .unwrap();
    let id = *browser.current.lock().unwrap().keys().next().unwrap();
    browser.listener().page_loaded(PageLoaded {
        page: PageId {
            browser: id,
            sequence: 2,
        },
        cause: None,
        url: Url::parse(HOME).unwrap(),
    });
    drain().await;
    let mut seen = navigations(&browser).len();
    let mut opened = || {
        let all = navigations(&browser);
        let new = all[seen..].iter().map(Url::to_string).collect::<Vec<_>>();
        seen = all.len();
        new
    };

    engine.app_focus(false);
    clock.pass(REFRESH_AFTER_AWAY - second);
    engine.app_focus(true);
    drain().await;
    assert_eq!(opened(), Vec::<String>::new(), "a short absence");

    engine.app_focus(false);
    clock.pass(REFRESH_AFTER_AWAY);
    engine.app_focus(true);
    drain().await;
    assert_eq!(opened(), [HOME], "Reload's GET of the last page");
    engine.app_focus(true);
    drain().await;
    assert_eq!(opened(), Vec::<String>::new(), "focus without leaving");

    engine.app_focus(false);
    *clock.0.lock().unwrap() -= chrono::TimeDelta::hours(1);
    engine.app_focus(true);
    drain().await;
    assert_eq!(opened(), Vec::<String>::new(), "a clock set back");

    // The surface left the screen while the app stayed in front.
    engine.leave("web").unwrap();
    clock.pass(REFRESH_AFTER_AWAY);
    engine.open(SITE, "web", SchoolWebEntry::Resume).unwrap();
    assert_eq!(opened(), [HOME], "a surface's Resume");

    // Time away counts from when the page left sight, whichever went first.
    engine.leave("web").unwrap();
    clock.pass(REFRESH_AFTER_AWAY);
    engine.app_focus(false);
    engine.app_focus(true);
    engine.open(SITE, "web", SchoolWebEntry::Resume).unwrap();
    drain().await;
    assert_eq!(opened(), [HOME]);

    engine.leave("web").unwrap();
    clock.pass(REFRESH_AFTER_AWAY);
    engine
        .open(SITE, "web", SchoolWebEntry::Go { url: COURSE.into() })
        .unwrap();
    assert_eq!(opened(), [COURSE], "an App link opens only its page");
    engine.shutdown().await;
}

// Time away reopens nothing where a reload would take something from the
// person or from Core, or has no session to check: the sign-in page itself
// (its own recovery and "I'll sign in myself" decide), a failed load (Retry
// is the person's), popups over the page (their pages work through it), a
// site without an account, an OTP enrollment (the person went to their
// authenticator app), and a web operation still writing the identity.
#[tokio::test]
async fn time_away_reopens_nothing_the_person_or_core_is_in_the_middle_of() {
    use super::engine::REFRESH_AFTER_AWAY;
    const HOME: &str = "https://lms.s.isct.ac.jp/2025/my/";
    const COURSE: &str = "https://lms.s.isct.ac.jp/2025/course/view.php?id=1";
    const SIGN_IN: &str = "https://isct.ex-tic.com/auth/session";
    let clock = HandClock::new();
    let away = |engine: &SchoolBrowserEngine| {
        engine.app_focus(false);
        clock.pass(REFRESH_AFTER_AWAY);
        engine.app_focus(true);
    };
    let browser = Arc::new(FakeBrowser::default());
    let engine = clock.engine(
        SchoolSessions::new(None, Arc::new(SchoolAuthService::new(EmptyVault))),
        browser.clone(),
    );
    let listener = browser.listener();
    let sequence = AtomicU64::new(1);
    let land = |id: BrowserId, raw: &str| {
        listener.page_loaded(PageLoaded {
            page: PageId {
                browser: id,
                sequence: sequence.fetch_add(1, Ordering::Relaxed) + 1,
            },
            cause: None,
            url: Url::parse(raw).unwrap(),
        });
    };
    let go = |url: &str| SchoolWebEntry::Go { url: url.into() };
    let view = |site: SchoolSite| {
        *browser
            .current
            .lock()
            .unwrap()
            .keys()
            .find(|id| id.site == site)
            .unwrap()
    };

    engine
        .open(SchoolSite::ScienceLms, "web", go(HOME))
        .unwrap();
    let lms = view(SchoolSite::ScienceLms);
    land(lms, SIGN_IN);
    drain().await;
    let before = navigations(&browser).len();
    away(&engine);
    drain().await;
    assert_eq!(navigations(&browser).len(), before, "the sign-in page");

    land(lms, HOME);
    drain().await;
    listener.load_failed(LoadFailed {
        page: PageId {
            browser: lms,
            sequence: sequence.fetch_add(1, Ordering::Relaxed) + 1,
        },
        cause: None,
        url: Some(Url::parse(COURSE).unwrap()),
        reason: LoadFailure::Offline,
        message: "The Internet connection appears to be offline.".into(),
    });
    away(&engine);
    drain().await;
    assert_eq!(navigations(&browser).len(), before, "a failed load");

    land(lms, HOME);
    drain().await;
    let opener = PageId {
        browser: lms,
        sequence: sequence.load(Ordering::Relaxed),
    };
    let NewWindowDecision::Popup(popup) = listener.new_window(window(opener, COURSE)) else {
        panic!("no popup");
    };
    away(&engine);
    drain().await;
    assert_eq!(navigations(&browser).len(), before, "a popup");
    listener.closed(popup);
    away(&engine);
    drain().await;
    assert_eq!(
        navigations(&browser).len(),
        before + 1,
        "the same page reopens once nothing is in the way"
    );

    engine
        .open(
            SchoolSite::Syllabus,
            "web",
            go(SchoolSite::Syllabus.start_url()),
        )
        .unwrap();
    let syllabus = view(SchoolSite::Syllabus);
    land(syllabus, SchoolSite::Syllabus.start_url());
    drain().await;
    away(&engine);
    drain().await;
    assert_eq!(navigations(&browser).len(), before + 1, "no account");

    engine
        .open(
            SchoolSite::SciencePortal,
            "settings",
            SchoolWebEntry::OtpSetup {
                username: "student".into(),
            },
        )
        .unwrap();
    let portal = browser.navigation(before + 1).await.browser;
    land(portal, "https://isct.ex-tic.com/idm/user/mfa_setting/");
    drain().await;
    assert!(engine.page(SchoolSite::SciencePortal).otp.is_some());
    away(&engine);
    drain().await;
    assert_eq!(navigations(&browser).len(), before + 2, "an OTP enrollment");
    engine.shutdown().await;

    // An App link whose identity write the platform has not answered.
    let store = GatedWebStore::new();
    let browser = Arc::new(FakeBrowser::default());
    let engine = clock.engine(verified_sessions(store.clone()), browser.clone());
    engine
        .open(SchoolSite::ScienceLms, "web", go(HOME))
        .unwrap();
    let lms = browser.navigation(0).await.browser;
    browser.listener().page_loaded(PageLoaded {
        page: PageId {
            browser: lms,
            sequence: 2,
        },
        cause: None,
        url: Url::parse(HOME).unwrap(),
    });
    drain().await;
    store.gate.send_replace(false);
    engine
        .open(SchoolSite::ScienceLms, "web", go(COURSE))
        .unwrap();
    store.handed(2).await;
    away(&engine);
    drain().await;
    store.gate.send_replace(true);
    assert_eq!(
        browser.navigation(1).await.command,
        BrowserAction::Navigate(Url::parse(COURSE).unwrap()),
        "the operation keeps its page"
    );
    drain().await;
    assert_eq!(navigations(&browser).len(), 2);
    engine.shutdown().await;
}
