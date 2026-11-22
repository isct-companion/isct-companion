use super::*;
use crate::net::one_answer::{Answer, AnswerSequence};
use crate::school_auth::{SchoolAuthProfile::TokyoTech, SchoolAuthService};
use crate::school_session::{tests::NoVault, SchoolSessions, Transport};

fn offline_attempt(transport: Arc<dyn Transport>) -> (SchoolSessions, Attempt) {
    let sessions =
        SchoolSessions::with_transport(transport, Arc::new(SchoolAuthService::new(NoVault)));
    sessions.assume_configured(TokyoTech);
    let attempt = Attempt::detached(&sessions, Site::Kyomu, Default::default());
    (sessions, attempt)
}

// The GetAccess account form from the login parser's account-vs-VPN regression.
const GETACCESS_FORM: &str = r#"<form name="login" method="post" action="/GetAccess/Login">
        <input name="usr_name"><input type="password" name="usr_password"></form>"#;

/// GetAccess's sign-in and 教務Web's own entry both mean the session is
/// gone, so the run rebuilds it through the SSO instead of failing as a
/// refusal (1.3.1 reported `Default.aspx` as "refused (302)").
#[test]
fn a_redirect_to_getaccess_or_the_kyomu_entry_means_the_session_expired() {
    assert_eq!(classify(200, None), Reply::Page);
    for (status, location) in [
        (
            302,
            "https://portal.nap.gsic.titech.ac.jp/GetAccess/ResourceList",
        ),
        (
            302,
            "https://portal.nap.gsic.titech.ac.jp/GetAccess/ResourceList?x=1",
        ),
        (
            301,
            " https://PORTAL.nap.gsic.titech.ac.jp/getaccess/Login ",
        ),
        (302, "/Titech/Default.aspx"),
        (302, "/titech/default.aspx?ReturnUrl=%2fTitech%2fStudent%2f"),
        (
            302,
            "https://kyomu0.gakumu.titech.ac.jp/Titech/Default.aspx",
        ),
    ] {
        assert_eq!(
            classify(status, Some(location)),
            Reply::SessionExpired,
            "{location}"
        );
    }
    // Another page of 教務Web, the GetAccess menu, another host (with the
    // entry's path too), a missing target or a server error is not a session
    // signal: rebuilding the session would not change it.
    for (status, location) in [
        (302, Some("/Titech/Student/")),
        (302, Some("https://other.example/Titech/Default.aspx")),
        (302, Some("https://portal.nap.gsic.titech.ac.jp/portal.pl")),
        (302, Some("https://other.example/GetAccess/ResourceList")),
        (302, None),
        (
            500,
            Some("https://portal.nap.gsic.titech.ac.jp/GetAccess/ResourceList"),
        ),
    ] {
        assert_eq!(classify(status, location), Reply::Unexpected(status));
    }
}

#[test]
fn a_capped_catalog_search_narrows_to_one_quarter() {
    let query = |quarter| CatalogSearch {
        code: "LA".into(),
        quarter,
        ..CatalogSearch::default()
    };
    let pairs = |quarter| -> Vec<(String, String)> {
        search_url(2026, &query(quarter))
            .unwrap()
            .query_pairs()
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect()
    };
    let whole = pairs(0);
    assert!(whole.contains(&("ShinkokuNoS".into(), "LA".into())));
    assert!(!whole.iter().any(|(key, _)| key == "Quarters"));
    assert!(pairs(3).contains(&("Quarters".into(), "3".into())));
    // Out-of-range quarters search the whole year, never an invalid value.
    assert!(!pairs(5).iter().any(|(key, _)| key == "Quarters"));
}

// 教務Web's maintenance page may come with an error status. It is the site's
// maintenance all the same: the host pauses with the notice, on a page read
// and a course search alike. Another error page stays the HTTP failure it is.
#[tokio::test]
async fn a_maintenance_page_with_an_error_status_pauses_the_host() {
    use crate::net::one_answer::OneAnswer;
    let answering = |body| {
        offline_attempt(Arc::new(OneAnswer {
            status: 503,
            content_type: "text/html; charset=utf-8",
            body,
        }))
    };
    let notice = |sessions: &SchoolSessions| {
        sessions
            .snapshot()
            .profile(TokyoTech)
            .maintenance
            .clone()
            .and_then(|maintenance| maintenance.notice)
    };

    const PAGE: &str = "<html><body><main><h1>ただいまメンテナンス中です</h1></main></body></html>";
    let (sessions, attempt) = answering(PAGE);
    let answer = page(&attempt, &MenuCache::default(), "grades").await;
    assert!(
        matches!(answer, Err(NetError::HostPaused { .. })),
        "{answer:?}"
    );
    assert!(notice(&sessions).is_some_and(|text| text.contains("メンテナンス中")));

    let (sessions, attempt) = answering("<html><body><p>Service Unavailable</p></body></html>");
    let answer = page(&attempt, &MenuCache::default(), "grades").await;
    assert!(matches!(answer, Err(NetError::Http(503))), "{answer:?}");
    assert_eq!(notice(&sessions), None);
}

/// Issue #64: a 修士 account reads its grades at the address its student
/// menu links (`PID2_2`), not the 学士 one 教務Web redirects it away from,
/// and the menu is read once per site instance.
#[tokio::test]
async fn a_page_is_read_at_the_address_the_student_menu_links() {
    const MENU: &str = r#"<html><body><div id="ctl00_sideMenu1_pnlStudent">
                <a id="ctl00_sideMenu1_HyperLink8" href="%E6%88%90%E7%B8%BE%E9%96%B2%E8%A6%A7/PID2_2.aspx">成績一覧</a>
                </div></body></html>"#;
    let grades = "/Titech/Student/%E6%88%90%E7%B8%BE%E9%96%B2%E8%A6%A7/PID2_2.aspx";
    let transport = Arc::new(AnswerSequence::new([
        ("/Titech/Student/", Answer::Html(200, MENU)),
        (grades, Answer::Html(200, MENU)),
        (grades, Answer::Html(200, GETACCESS_FORM)),
        (grades, Answer::Redirect("/Titech/Default.aspx")),
        (grades, Answer::Html(403, "")),
    ]));
    let (_sessions, attempt) = offline_attempt(transport.clone());
    let cache = MenuCache::default();
    // A valid menu at the grade address is an unfamiliar grade page.
    let answer = page(&attempt, &cache, "grades").await;
    assert!(matches!(answer, Err(NetError::Invalid(_))), "{answer:?}");

    // Losing the session after the menu was cached is recoverable. A
    // denied page stays a refusal and cannot produce an unavailable payload.
    for expected in ["sign-in", "sign-in", "http-403"] {
        let error = page(&attempt, &cache, "grades").await.unwrap_err();
        assert_eq!(error.kind(), expected);
    }

    // The menu links no 科目から page: an error, never another address.
    let answer = page(&attempt, &cache, "declared").await;
    assert!(
        matches!(&answer, Err(NetError::Invalid(reason)) if reason.contains("declared")),
        "{answer:?}"
    );
    transport.assert_consumed();
}

#[tokio::test]
async fn a_login_form_instead_of_the_menu_or_catalog_requests_a_new_session() {
    let transport = Arc::new(AnswerSequence::new([
        ("/Titech/Student/", Answer::Html(200, GETACCESS_FORM)),
        (
            crate::catalog::KYOMU_SEARCH_PATH,
            Answer::Html(200, GETACCESS_FORM),
        ),
    ]));
    let (_sessions, attempt) = offline_attempt(transport.clone());
    let menu = page(&attempt, &MenuCache::default(), "grades")
        .await
        .unwrap_err();
    let query = CatalogSearch {
        code: "CSC".into(),
        ..CatalogSearch::default()
    };
    let catalog = search(&attempt, 2026, &query).await.unwrap_err();
    transport.assert_consumed();
    assert_eq!([menu.kind(), catalog.kind()], ["sign-in", "sign-in"]);
}
