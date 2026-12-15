//! The identity Core and the web view give each other where Core keeps it for
//! the web (`web-cookie-records`), over the sessions a shell would hold.
use super::*;
use crate::{
    school_auth::SchoolAuthService,
    school_session::{
        tests::WebStore, Hold, SchoolSessions, SchoolSignInProblem, SchoolSignInProblemKind,
    },
};

const PROFILE: SchoolAuthProfile = SchoolAuthProfile::Science;

/// The store as it stands when Extic's session is `idp`, beside the LMS's
/// session, the other account's cookies and another site's.
fn holds(store: &WebStore, idp: &str) {
    let read = |name: &str, value: &str, domain: &str| WebCookieRead {
        name: name.into(),
        value: value.into(),
        domain: domain.into(),
        path: "/".into(),
        secure: true,
        http_only: false,
        same_site: None,
        expires: None,
    };
    *store.held.lock().unwrap() = vec![
        read("_idp", idp, "isct.ex-tic.com"),
        read("MoodleSession", "m", "lms.s.isct.ac.jp"),
        read("AUTH_SESSION_ID", "t", ".titech.ac.jp"),
        read("ASP.NET_SessionId", "k", "kyomu0.gakumu.titech.ac.jp"),
        read("other", "o", "example.com"),
    ];
}

fn hold(kind: SchoolSignInProblemKind) -> Hold {
    Hold {
        until: crate::clock::now() + chrono::Duration::minutes(5),
        problem: SchoolSignInProblem {
            kind,
            message: String::new(),
        },
    }
}

/// What the first view of `profile` is given, and its identity's generation.
async fn cold(
    sessions: &SchoolSessions,
    store: &WebStore,
    profile: SchoolAuthProfile,
) -> (Vec<String>, u64) {
    let (write, identity) = sessions
        .seed_cold(profile, CancellationToken::new())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(write.landed().await, Ok(()));
    let written = store.writes.lock().unwrap().last().unwrap().clone();
    let lines = written.into_iter().map(|cookie| cookie.set_cookie);
    (lines.collect(), identity)
}

// The web's sign-in survives a relaunch: the identity a page landing signed in
// left in the store is what the next process writes before its first page,
// each account its own with the attributes the platform reports (the
// GetAccess cookie's leading dot above all: without it 教務Web never sees it),
// and no site's session with it.
//
// A landing ends an ordinary hold and never one nobody goes through; the same
// value confirms the identity in its generation. An identity the web refused
// is not written again, and cookies read before a sign-out or reset are
// dropped.
#[tokio::test]
async fn the_identity_a_page_landed_with_opens_the_first_page_of_the_next_process() {
    let vault = crate::secret_parts::tests::LimitedVault::with_limit(None);
    let store = WebStore::open();
    let launch = || {
        let auth = Arc::new(SchoolAuthService::new(vault.clone()));
        let sessions = SchoolSessions::new(None, auth);
        assert!(sessions.attach_web(store.clone()));
        sessions
    };
    let sessions = launch();
    holds(&store, "web");
    let stale = sessions.account_generation(PROFILE);
    sessions.reset(false, false).await.unwrap();
    let read: Vec<WebCookie> = store
        .held
        .lock()
        .unwrap()
        .iter()
        .map(WebCookieRead::cookie)
        .collect();
    sessions.0.take_web(PROFILE, stale, &read).await;
    let identity = &sessions.0.account(PROFILE).identity;
    assert!(identity.current().is_none());

    identity.set_configured(true);
    identity.assume_hold(hold(SchoolSignInProblemKind::Network));
    sessions.read_web_identity(PROFILE).await;
    sessions
        .read_web_identity(SchoolAuthProfile::TokyoTech)
        .await;
    let adopted = sessions.fresh(PROFILE).expect("a landing is verified");
    assert_eq!(identity.held_until(), None, "an ordinary hold is over");

    // Found invalid, then landed on with the same value: good again.
    identity.invalidate(adopted);
    identity.assume_hold(hold(SchoolSignInProblemKind::RateLimited));
    sessions.read_web_identity(PROFILE).await;
    assert_eq!(identity.fresh(), Some(adopted));
    assert!(identity.held_firm().is_some());

    let sessions = launch();
    let (written, generation) = cold(&sessions, &store, PROFILE).await;
    assert_eq!(written, ["_idp=web; Path=/; Secure"]);
    let (tokyo, _) = cold(&sessions, &store, SchoolAuthProfile::TokyoTech).await;
    assert_eq!(
        tokyo,
        ["AUTH_SESSION_ID=t; Domain=.titech.ac.jp; Path=/; Secure"]
    );

    sessions.cold_refused(PROFILE, generation).await;
    let nothing = launch().seed_cold(PROFILE, CancellationToken::new()).await;
    assert!(nothing.unwrap().is_none());
}

// Android names a host-only cookie's host in `domain` too. Written back as
// such, the provider's session would become a domain cookie beside the one
// the provider sets, and the sign-in would be lost to whichever goes first.
#[test]
fn a_cookie_android_reports_keeps_its_host_or_its_domain() {
    let written = |line: &str| {
        let cookie = WebCookieRead::from_cookie_info(line).unwrap().cookie();
        (cookie.url, cookie.set_cookie)
    };
    assert_eq!(
        written("_idp=a=b%3D; domain=isct.ex-tic.com; path=/; secure; httponly; samesite=lax"),
        (
            "https://isct.ex-tic.com/".into(),
            "_idp=a=b%3D; Path=/; Secure; HttpOnly; SameSite=Lax".into()
        )
    );
    assert_eq!(
        written(
            "AUTH_SESSION_ID=t; domain=.titech.ac.jp; path=/; \
             expires=Thu, 31 Dec 2026 00:00:00 GMT; secure"
        ),
        (
            "https://titech.ac.jp/".into(),
            "AUTH_SESSION_ID=t; Domain=.titech.ac.jp; Path=/; Secure; \
             Expires=Thu, 31 Dec 2026 00:00:00 GMT"
                .into()
        )
    );
}
