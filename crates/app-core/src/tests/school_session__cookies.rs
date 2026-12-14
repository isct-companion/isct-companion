//! The rules for the web view's cookies where Core keeps them: which
//! identity is the same, what a read gives each account, and what it replaces.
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

// Extic's session is the Science identity, GetAccess's `.titech.ac.jp` cookie
// the Tokyo Tech one; an account's other school cookies are its web site
// session, and no other site's cookie is taken. Every attribute the platform
// reports is kept, the leading dot above all: dotless, WebKit and WebView2
// make the GetAccess cookie host-only and 教務Web never sees it.
#[test]
fn a_read_is_split_by_account_and_keeps_every_attribute() {
    let read = |name: &str, domain: &str, path: &str| WebCookieRead {
        name: name.into(),
        value: "v".into(),
        domain: domain.into(),
        path: path.into(),
        secure: true,
        http_only: false,
        same_site: None,
        expires: None,
    };
    let cookies: Vec<WebCookie> = [
        read("AUTH_SESSION_ID", ".titech.ac.jp", "/"),
        read("ASP.NET_SessionId", "kyomu0.gakumu.titech.ac.jp", "/Titech"),
        read("MoodleSession", "lms.s.isct.ac.jp", "/2025"),
        read("other", "example.com", "/"),
        WebCookieRead {
            http_only: true,
            same_site: Some("None".into()),
            expires: Some(1_800_000_000),
            ..read("_idp", "isct.ex-tic.com", "/")
        },
    ]
    .iter()
    .map(WebCookieRead::cookie)
    .collect();
    let lines = |cookies: &[WebCookie]| -> Vec<String> {
        cookies
            .iter()
            .map(|cookie| cookie.set_cookie.clone())
            .collect()
    };
    let tokyo = split(SchoolAuthProfile::TokyoTech, &cookies);
    assert_eq!(
        lines(&tokyo.identity),
        ["AUTH_SESSION_ID=v; Domain=.titech.ac.jp; Path=/; Secure"]
    );
    assert_eq!(
        lines(&tokyo.site),
        ["ASP.NET_SessionId=v; Path=/Titech; Secure"]
    );
    let science = split(SchoolAuthProfile::Science, &cookies);
    assert_eq!(
        lines(&science.identity),
        ["_idp=v; Path=/; Secure; HttpOnly; SameSite=None; Expires=Fri, 15 Jan 2027 08:00:00 GMT"]
    );
    assert_eq!(
        lines(&science.site),
        ["MoodleSession=v; Path=/2025; Secure"]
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
