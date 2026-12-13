//! The cookie manager's pure rules: which identity is the same, which one a
//! cold view gets, how Android's bare reads are completed and split, and the
//! account fingerprint. The records' CRC, generations and barrier are in
//! `school_session.rs`, where the sessions are.
use super::*;

fn cookie(url: &str, line: &str) -> WebCookie {
    WebCookie {
        url: url.into(),
        set_cookie: line.into(),
    }
}

const EXTIC: &str = "https://isct.ex-tic.com/auth/session";

// A web sign-in of its own replaces the session cookie's value; pages adding
// cookies of their own do not make it another identity. An empty identity is
// never the same as anything.
#[test]
fn the_same_identity_is_every_cookie_of_it_with_the_same_value() {
    let core = vec![cookie(EXTIC, "_idp=a; Path=/; Secure; HttpOnly")];
    let web = vec![
        cookie(EXTIC, "_idp=a; Path=/; Secure"),
        cookie(EXTIC, "_ga=1; Path=/"),
    ];
    assert!(same_identity(&core, &web));
    let signed_in_again = vec![cookie(EXTIC, "_idp=b; Path=/; Secure")];
    assert!(!same_identity(&core, &signed_in_again));
    // The same name under another path is another cookie.
    let elsewhere = vec![cookie(EXTIC, "_idp=a; Path=/auth")];
    assert!(!same_identity(&core, &elsewhere));
    assert!(!same_identity(&[], &web));
}

// A cold view gets the identity the school confirmed last; an invalid one is
// never written, and on a tie Core's shared identity wins.
#[test]
fn a_cold_view_gets_the_latest_confirmed_identity_never_an_invalid_one() {
    let at = |at| RecordState::Confirmed { at };
    assert_eq!(choose(Some((3, at(10))), Some(at(20))), Some(Chosen::Web));
    assert_eq!(
        choose(Some((3, at(20))), Some(at(20))),
        Some(Chosen::Shared(3))
    );
    assert_eq!(
        choose(
            Some((3, RecordState::Unconfirmed)),
            Some(RecordState::Invalid)
        ),
        Some(Chosen::Shared(3))
    );
    assert_eq!(
        choose(
            Some((3, RecordState::Invalid)),
            Some(RecordState::Unconfirmed)
        ),
        Some(Chosen::Web)
    );
    assert_eq!(choose(Some((3, RecordState::Invalid)), None), None);
    assert_eq!(choose(None, None), None);
}

// Android's CookieManager gives names and values per URL only. A value two
// Tokyo Tech hosts both got is GetAccess's `.titech.ac.jp` cookie, and it
// keeps the leading dot (dotless, WebKit and WebView2 make it host-only and
// 教務Web never sees it); one only a deeper path saw keeps that path. A
// platform that reports the domain is taken as it says; a non-school cookie
// is dropped. Split by account, the Tokyo Tech identity is what GetAccess's
// pages get, the rest is the web's site session.
#[test]
fn bare_reads_are_completed_by_the_school_host_rules_and_split_by_account() {
    let bare = |url: &str, name: &str, value: &str| WebCookieRead {
        url: url.into(),
        name: name.into(),
        value: value.into(),
        domain: None,
        path: None,
        secure: None,
        http_only: None,
        expires: None,
    };
    let completed = complete(vec![
        bare(
            "https://portal.nap.gsic.titech.ac.jp/",
            "AUTH_SESSION_ID",
            "g",
        ),
        bare(
            "https://kyomu0.gakumu.titech.ac.jp/",
            "AUTH_SESSION_ID",
            "g",
        ),
        bare(
            "https://kyomu0.gakumu.titech.ac.jp/Titech/",
            "AUTH_SESSION_ID",
            "g",
        ),
        bare(
            "https://kyomu0.gakumu.titech.ac.jp/Titech/",
            "ASP.NET_SessionId",
            "k",
        ),
        bare("https://lms.s.isct.ac.jp/2025/", "MoodleSession", "m"),
        bare("https://example.com/", "other", "x"),
        WebCookieRead {
            url: "https://isct.ex-tic.com/".into(),
            name: "_idp".into(),
            value: "e".into(),
            domain: Some("isct.ex-tic.com".into()),
            path: Some("/".into()),
            secure: Some(true),
            http_only: Some(true),
            expires: Some(1_800_000_000),
        },
    ]);
    let line = |name: &str| {
        completed
            .iter()
            .find(|cookie| cookie.set_cookie.starts_with(&format!("{name}=")))
            .map(|cookie| cookie.set_cookie.as_str())
    };
    assert_eq!(
        line("AUTH_SESSION_ID"),
        Some("AUTH_SESSION_ID=g; Domain=.titech.ac.jp; Path=/; Secure")
    );
    assert_eq!(
        line("ASP.NET_SessionId"),
        Some("ASP.NET_SessionId=k; Path=/Titech; Secure")
    );
    assert_eq!(
        line("MoodleSession"),
        Some("MoodleSession=m; Path=/2025; Secure")
    );
    assert_eq!(
        line("_idp"),
        Some("_idp=e; Path=/; Secure; HttpOnly; Expires=Fri, 15 Jan 2027 08:00:00 GMT")
    );
    assert!(line("other").is_none());

    let tokyo = split(SchoolAuthProfile::TokyoTech, &completed);
    let names = |cookies: &[WebCookie]| -> Vec<String> {
        cookies
            .iter()
            .map(|cookie| cookie.set_cookie.split('=').next().unwrap().to_owned())
            .collect()
    };
    assert_eq!(names(&tokyo.identity), ["AUTH_SESSION_ID"]);
    assert_eq!(names(&tokyo.site), ["ASP.NET_SessionId"]);
    let science = split(SchoolAuthProfile::Science, &completed);
    assert_eq!(names(&science.identity), ["_idp"]);
    assert_eq!(names(&science.site), ["MoodleSession"]);
    // Completed lines read back as the cookies they were.
    assert!(same_identity(&tokyo.identity, &completed));
}

// The account check compares keyed fingerprints only: the portal's capitals
// match a page's lower case, and another device's key gives another value.
#[test]
fn an_account_matches_by_its_device_keyed_fingerprint() {
    let key = [7_u8; 32];
    assert!(matches_account(
        &key,
        "24B12345",
        &["x".into(), "24b12345 ".into()]
    ));
    assert!(!matches_account(&key, "24B12345", &["24B12346".into()]));
    assert_ne!(
        fingerprint(&key, "24B12345"),
        fingerprint(&[8_u8; 32], "24B12345")
    );
}

// A read keeps the web's site session by cookie: what the signed-in pages get
// is replaced (a cookie the site deleted goes), and the cookies of pages not
// read this time stay as they were.
#[test]
fn a_read_replaces_only_the_cookies_of_the_signed_in_pages() {
    let lms = |line: &str| cookie("https://lms.s.isct.ac.jp/2025", line);
    let portal = |line: &str| cookie("https://isct.ac.jp/", line);
    let old = vec![
        lms("MoodleSession=old; Path=/2025"),
        lms("gone=1; Path=/2025"),
        portal("portal=p; Domain=.isct.ac.jp; Path=/"),
    ];
    let fresh = vec![
        lms("MoodleSession=new; Path=/2025"),
        portal("portal=other; Domain=.isct.ac.jp; Path=/"),
    ];
    let page = Url::parse("https://lms.s.isct.ac.jp/2025/my/").unwrap();
    let lines: Vec<String> = merge_site(&old, &fresh, std::slice::from_ref(&page))
        .into_iter()
        .map(|cookie| cookie.set_cookie)
        .collect();
    // The `.isct.ac.jp` cookie reaches the LMS page too, so it is the LMS
    // page's to replace.
    assert_eq!(
        lines,
        [
            "portal=other; Domain=.isct.ac.jp; Path=/",
            "MoodleSession=new; Path=/2025"
        ]
    );
    let elsewhere = Url::parse("https://kyomu0.gakumu.titech.ac.jp/Titech/").unwrap();
    assert_eq!(merge_site(&old, &fresh, &[elsewhere]).len(), old.len());
    assert!(merge_site(&old, &fresh, &[]).len() == old.len());
}
