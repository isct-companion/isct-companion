//! The identity from a sign-in by hand to Core and on to the first view of the
//! next process (`volatile-web-sessions`), over the sessions a shell would hold.
use super::*;
use crate::{
    school::session::auth::SchoolAuthService,
    school::session::tests::WebStore,
    school::session::{Hold, SchoolSessions, SchoolSignInProblem, SchoolSignInProblemKind},
};

const PROFILE: SchoolAuthProfile = SchoolAuthProfile::Science;

/// What a store holds when Extic's session is `idp`, beside the LMS's
/// session, the other account's cookies and another site's.
fn holds(idp: &str) -> Vec<WebCookie> {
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
    [
        read("_idp", idp, "isct.ex-tic.com"),
        read("MoodleSession", "m", "lms.s.isct.ac.jp"),
        read("AUTH_SESSION_ID", "t", ".titech.ac.jp"),
        read("ASP.NET_SessionId", "k", "kyomu0.gakumu.titech.ac.jp"),
        read("other", "o", "example.com"),
    ]
    .iter()
    .map(WebCookieRead::cookie)
    .collect()
}

fn hold(kind: SchoolSignInProblemKind) -> Hold {
    Hold {
        until: app_infra::clock::now() + chrono::Duration::minutes(5),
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

// A sign-in by hand survives a relaunch: the identity its store ended with
// is what the next process writes before its first page,
// each account its own with the attributes the platform reports (the
// GetAccess cookie's leading dot above all: without it 教務Web never sees it),
// and no site's session with it.
//
// It ends an ordinary hold and never one nobody goes through; the same
// value confirms the identity in its generation. An identity the web refused
// is not written again, and cookies read before a sign-out or reset are
// dropped.
#[tokio::test]
async fn the_identity_of_a_sign_in_by_hand_opens_the_first_page_of_the_next_process() {
    let vault = app_infra::vault::secret_parts::tests::LimitedVault::with_limit(None);
    let store = WebStore::open();
    let launch = || {
        let auth = Arc::new(SchoolAuthService::new(vault.clone()));
        let sessions = SchoolSessions::new(None, auth);
        assert!(sessions.attach_web(store.clone()));
        sessions
    };
    let sessions = launch();
    let read = holds("web");
    let stale = sessions.account_generation(PROFILE);
    sessions.reset(false, false).await.unwrap();
    sessions.0.take_web(PROFILE, stale, &read).await;
    let identity = &sessions.0.account(PROFILE).identity;
    assert!(identity.current().is_none());

    identity.set_configured(true);
    identity.assume_hold(hold(SchoolSignInProblemKind::Network));
    let take = async |profile| {
        let now = sessions.account_generation(profile);
        sessions.0.take_web(profile, now, &read).await;
    };
    take(PROFILE).await;
    take(SchoolAuthProfile::TokyoTech).await;
    let adopted = sessions.fresh(PROFILE).expect("the school accepted it");
    assert_eq!(identity.held_until(), None, "an ordinary hold is over");

    // Found invalid, then signed in with the same value: good again.
    identity.invalidate(adopted);
    identity.assume_hold(hold(SchoolSignInProblemKind::RateLimited));
    take(PROFILE).await;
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
