use super::*;

/// A request is only sent to its own host over https, so one host's cookies
/// can never go to another; a paused host fails without sending.
#[tokio::test]
async fn send_refuses_foreign_urls_and_paused_hosts_before_the_network() {
    let http = Http::new().unwrap();
    for raw in [
        "https://lms.s.isct.ac.jp/2025/my/",
        "http://kyomu0.gakumu.titech.ac.jp/Titech/",
        "https://kyomu0.gakumu.titech.ac.jp:8443/Titech/",
        "https://user@kyomu0.gakumu.titech.ac.jp/Titech/",
    ] {
        let request = NetRequest::get(Host::Kyomu, Url::parse(raw).unwrap());
        assert!(
            matches!(http.send(request).await, Err(NetError::Invalid(_))),
            "{raw}"
        );
    }

    http.report_maintenance(Host::Moodle);
    let request = NetRequest::get(
        Host::Moodle,
        Url::parse("https://lms.s.isct.ac.jp/2025/my/").unwrap(),
    );
    assert!(matches!(
        http.send(request).await,
        Err(NetError::HostPaused {
            host: Host::Moodle,
            ..
        })
    ));
}
