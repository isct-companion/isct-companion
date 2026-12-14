//! What Core and the web view give each other where Core keeps the web's
//! cookies (`web-cookie-records`), over the sessions a shell would hold.
use super::*;
use crate::{
    school_auth::SchoolAuthService,
    school_session::{
        tests::{extic, NoVault, WebStore},
        Hold, SchoolSessions, SchoolSignInProblem, SchoolSignInProblemKind,
    },
};

const PROFILE: SchoolAuthProfile = SchoolAuthProfile::Science;
const LMS_HOME_PAGE: &str = "https://lms.s.isct.ac.jp/2025/my/";

fn web(name: &str, value: &str, domain: &str) -> WebCookieRead {
    WebCookieRead {
        name: name.into(),
        value: value.into(),
        domain: domain.into(),
        path: "/".into(),
        secure: true,
        http_only: true,
        same_site: None,
        expires: None,
    }
}

/// The store as it stands when Extic's session is `idp` and the LMS's `lms`.
fn holds(store: &WebStore, idp: &str, lms: &str) {
    *store.held.lock().unwrap() = vec![
        web("_idp", idp, "isct.ex-tic.com"),
        web("MoodleSession", lms, "lms.s.isct.ac.jp"),
    ];
}

fn from(landed: bool, pages: &[&str]) -> Harvest {
    Harvest {
        landed,
        pages: pages
            .iter()
            .map(|page| url::Url::parse(page).unwrap())
            .collect(),
    }
}

/// What the account's web site session holds for the LMS.
fn lms(sessions: &SchoolSessions) -> Option<String> {
    guard(&sessions.0.account(PROFILE).web_site)
        .first()
        .map(|cookie| cookie.set_cookie.split(';').next().unwrap().to_owned())
}

fn idp(sessions: &SchoolSessions) -> Option<(String, u64)> {
    let (snapshot, generation) = sessions.0.account(PROFILE).identity.current()?;
    let value = snapshot.cookies[0].set_cookie.split(';').next().unwrap();
    Some((value.to_owned(), generation))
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

// A page landing signed in gives the account its identity, whoever signed in
// there (`9bn6wb`): a new value is adopted as verified, the same value
// confirms the one Core has, in its generation. Either ends an ordinary hold
// and never one nobody goes through. Until a page lands, all views share
// Extic's one session cookie, which may be half a sign-in, so nothing else
// takes an identity; site cookies come only from the views on a signed-in
// page. Cookies read in an account generation a barrier has moved past are
// dropped.
#[tokio::test]
async fn a_landing_adopts_a_new_identity_and_confirms_the_same_one() {
    let store = WebStore::open();
    let sessions = SchoolSessions::new(None, Arc::new(SchoolAuthService::new(NoVault)));
    assert!(sessions.attach_web(store.clone()));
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
    let landed = || from(true, &[LMS_HOME_PAGE]);
    sessions.0.take_web(PROFILE, stale, &read, &landed()).await;
    assert_eq!((lms(&sessions), idp(&sessions)), (None, None));

    let identity = &sessions.0.account(PROFILE).identity;
    identity.set_configured(true);
    identity.assume_hold(hold(SchoolSignInProblemKind::Network));
    sessions.harvest(vec![(PROFILE, landed())]).await;
    let (value, adopted) = idp(&sessions).unwrap();
    assert_eq!(value, "_idp=web");
    assert_eq!(lms(&sessions).as_deref(), Some("MoodleSession=m"));
    assert_eq!(sessions.fresh(PROFILE), Some(adopted));
    assert_eq!(identity.held_until(), None, "an ordinary hold is over");

    // Half a sign-in later, on the way to the background: only the portal is
    // signed in, then the LMS view is back on its dashboard.
    holds(&store, "half", "guest");
    let portal = "https://isct.ex-tic.com/idm/user/portal/";
    sessions
        .harvest(vec![(PROFILE, from(false, &[portal]))])
        .await;
    assert_eq!(lms(&sessions).as_deref(), Some("MoodleSession=m"));
    sessions
        .harvest(vec![(PROFILE, from(false, &[LMS_HOME_PAGE]))])
        .await;
    assert_eq!(lms(&sessions).as_deref(), Some("MoodleSession=guest"));
    assert_eq!(idp(&sessions), Some((value, adopted)));

    // Found invalid, then landed on with the same value: good again, and the
    // firm hold stays.
    holds(&store, "web", "m");
    identity.invalidate(adopted);
    identity.assume_hold(hold(SchoolSignInProblemKind::RateLimited));
    sessions.harvest(vec![(PROFILE, landed())]).await;
    assert_eq!(identity.usable().map(|(_, at)| at), Some(adopted));
    assert!(identity.held_firm().is_some());
}

// A cold view gets the web's site session and the identity before its first
// page, without a verification. Landing on the identity provider's sign-in
// page after that proves the identity invalid, and no view gets it again; a
// write whose account moved on by its turn never reaches the platform.
#[tokio::test]
async fn a_cold_write_carries_the_saved_web_session_and_a_refusal_invalidates_it() {
    let site = WebCookie {
        url: "https://lms.s.isct.ac.jp/2025".into(),
        set_cookie: "MoodleSession=m; Path=/2025; Secure".into(),
    };
    let ready = |store: &Arc<WebStore>| {
        let sessions = SchoolSessions::new(None, Arc::new(SchoolAuthService::new(NoVault)));
        assert!(sessions.attach_web(store.clone()));
        let site = site.clone();
        async move {
            sessions.0.restore(PROFILE).await;
            let account = sessions.0.account(PROFILE);
            *guard(&account.web_site) = vec![site];
            let generation = account.identity.restore(extic("t1"), false).unwrap();
            (sessions, generation)
        }
    };
    let cancel = CancellationToken::new();
    let store = WebStore::open();
    let (sessions, generation) = ready(&store).await;
    let mut cold = sessions
        .seed_cold(PROFILE, cancel.clone())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(cold.identity, Some(generation));
    assert_eq!(cold.write.ended().await, Ok(()));
    let mut written = vec![site.clone()];
    written.extend(extic("t1").cookies);
    assert_eq!(store.writes.lock().unwrap()[0], written);

    sessions.cold_refused(PROFILE, generation).await;
    let cold = sessions
        .seed_cold(PROFILE, cancel.clone())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(cold.identity, None, "an invalid identity is never written");

    let held = WebStore::shut();
    let (sessions, _) = ready(&held).await;
    let mut first = sessions
        .seed_cold(PROFILE, cancel.clone())
        .await
        .unwrap()
        .unwrap();
    let mut second = sessions.seed_cold(PROFILE, cancel).await.unwrap().unwrap();
    // The platform has the first one; the second waits behind it.
    tokio::task::yield_now().await;
    sessions.reset(false, false).await.unwrap();
    held.release();
    assert_eq!(first.write.ended().await, Ok(()));
    assert_eq!(second.write.ended().await, Err(WebStop::Stale));
    assert_eq!(held.writes.lock().unwrap().len(), 1);
}
