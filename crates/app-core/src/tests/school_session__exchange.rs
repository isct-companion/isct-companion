//! What Core and the web view give each other where Core keeps the web's
//! cookies (`web-cookie-records`), over the sessions a shell would hold.
use super::*;
use crate::{
    school_auth::SchoolAuthService,
    school_session::{
        tests::WebStore, Hold, SchoolSessions, SchoolSignInProblem, SchoolSignInProblemKind,
    },
};

const PROFILE: SchoolAuthProfile = SchoolAuthProfile::Science;
const LMS_HOME_PAGE: &str = "https://lms.s.isct.ac.jp/2025/my/";
const KYOMU_PAGE: &str = "https://kyomu0.gakumu.titech.ac.jp/Titech/Student/";

/// The store as it stands when Extic's session is `idp` and the LMS's `lms`,
/// beside the other account's cookies and another site's.
fn holds(store: &WebStore, idp: &str, lms: &str) {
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
        read("MoodleSession", lms, "lms.s.isct.ac.jp"),
        read("AUTH_SESSION_ID", "t", ".titech.ac.jp"),
        read("ASP.NET_SessionId", "k", "kyomu0.gakumu.titech.ac.jp"),
        read("other", "o", "example.com"),
    ];
}

fn from(landed: bool, page: &str) -> Harvest {
    Harvest {
        landed,
        pages: vec![url::Url::parse(page).unwrap()],
    }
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
) -> (Vec<String>, Option<u64>) {
    let mut cold = sessions
        .seed_cold(profile, CancellationToken::new())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(cold.write.ended().await, Ok(()));
    let written = store.writes.lock().unwrap().last().unwrap().clone();
    let lines = written.into_iter().map(|cookie| cookie.set_cookie);
    (lines.collect(), cold.identity)
}

// The web's session survives a relaunch: what a page landing signed in left
// in the store is what the next process writes before its first page, each
// account its own cookies with the attributes the platform reports (the
// GetAccess cookie's leading dot above all: without it 教務Web never sees it).
//
// Only a landing gives an identity (`9bn6wb`), since all views share Extic's
// one session cookie, which may be half a sign-in. It ends an ordinary hold
// and never one nobody goes through; the same value confirms the identity in
// its generation. An identity the web refused is not written again, and
// cookies read before a sign-out or reset are dropped.
#[tokio::test]
async fn the_web_session_a_page_landed_with_opens_the_first_page_of_the_next_process() {
    let vault = crate::secret_parts::tests::LimitedVault::with_limit(None);
    let store = WebStore::open();
    let launch = || {
        let auth = Arc::new(SchoolAuthService::new(vault.clone()));
        let sessions = SchoolSessions::new(None, auth);
        assert!(sessions.attach_web(store.clone()));
        sessions
    };
    let sessions = launch();
    holds(&store, "web", "m");
    let stale = sessions.account_generation(PROFILE);
    sessions.reset(false, false).await.unwrap();
    let read: Vec<WebCookie> = store
        .held
        .lock()
        .unwrap()
        .iter()
        .map(WebCookieRead::cookie)
        .collect();
    let landed = from(true, LMS_HOME_PAGE);
    sessions.0.take_web(PROFILE, stale, &read, &landed).await;
    let identity = &sessions.0.account(PROFILE).identity;
    assert!(identity.current().is_none());

    identity.set_configured(true);
    identity.assume_hold(hold(SchoolSignInProblemKind::Network));
    sessions
        .harvest(vec![
            (PROFILE, landed.clone()),
            (SchoolAuthProfile::TokyoTech, from(true, KYOMU_PAGE)),
        ])
        .await;
    let adopted = sessions.fresh(PROFILE).expect("a landing is verified");
    assert_eq!(identity.held_until(), None, "an ordinary hold is over");

    // Half a sign-in later, on the way to the background with the LMS view on
    // its dashboard: its site cookie is taken, the identity is not.
    holds(&store, "half", "m2");
    sessions
        .harvest(vec![(PROFILE, from(false, LMS_HOME_PAGE))])
        .await;

    // Found invalid, then landed on with the same value: good again.
    holds(&store, "web", "m2");
    identity.invalidate(adopted);
    identity.assume_hold(hold(SchoolSignInProblemKind::RateLimited));
    sessions.harvest(vec![(PROFILE, landed)]).await;
    assert_eq!(identity.fresh(), Some(adopted));
    assert!(identity.held_firm().is_some());

    let sessions = launch();
    let (written, generation) = cold(&sessions, &store, PROFILE).await;
    assert_eq!(
        written,
        [
            "MoodleSession=m2; Path=/; Secure",
            "_idp=web; Path=/; Secure"
        ]
    );
    let (tokyo, _) = cold(&sessions, &store, SchoolAuthProfile::TokyoTech).await;
    assert_eq!(
        tokyo,
        [
            "ASP.NET_SessionId=k; Path=/; Secure",
            "AUTH_SESSION_ID=t; Domain=.titech.ac.jp; Path=/; Secure"
        ]
    );

    sessions.cold_refused(PROFILE, generation.unwrap()).await;
    let (written, generation) = cold(&launch(), &store, PROFILE).await;
    assert_eq!(written, ["MoodleSession=m2; Path=/; Secure"]);
    assert_eq!(generation, None);
}
