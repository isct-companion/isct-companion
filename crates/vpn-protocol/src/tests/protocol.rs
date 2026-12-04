use super::*;

fn limits() -> IdleLimits {
    IdleLimits {
        quiet_secs: 300,
        unused_secs: 1800,
        use_bytes: 2048,
        use_window_secs: 60,
    }
}

/// The daemon and the app agree on these exact strings; a rename here would
/// silently break every installed helper.
#[test]
fn commands_and_events_use_the_wire_names() {
    assert_eq!(
        Command::from_line(
            r#"{"op":"start","cookie":"MRHSession=a; F5_ST=b","idle":{"quiet_secs":300,"unused_secs":1800,"use_bytes":2048,"use_window_secs":60}}"#
        )
        .unwrap(),
        Command::Start {
            cookie: SessionCookie::new("MRHSession=a; F5_ST=b").unwrap(),
            idle: limits(),
        }
    );
    for line in [
        r#"{"op":"hello"}"#,
        r#"{"op":"stop"}"#,
        r#"{"op":"release"}"#,
    ] {
        assert!(Command::from_line(line).is_ok(), "{line}");
    }
    assert_eq!(
        Command::from_line(r#"{"op":"standby","bypass":["131.112.12.180"]}"#).unwrap(),
        Command::Standby {
            bypass: vec![std::net::Ipv4Addr::new(131, 112, 12, 180)]
        }
    );
    assert_eq!(
        Command::from_line(r#"{"op":"routes","v4":["162.159.135.42"],"v6":["2606:4700::1"]}"#)
            .unwrap(),
        Command::Routes {
            v4: vec![std::net::Ipv4Addr::new(162, 159, 135, 42)],
            v6: vec!["2606:4700::1".parse().unwrap()],
        }
    );
    assert_eq!(Event::Demand.to_line(), r#"{"event":"demand"}"#);
    assert_eq!(
        Event::Tunnel {
            tunnel: Tunnel::Up {
                address: "10.1.2.3".into(),
                expires: Some(1)
            }
        }
        .to_line(),
        r#"{"event":"tunnel","tunnel":{"state":"up","address":"10.1.2.3","expires":1}}"#
    );
    assert_eq!(
        Event::Tunnel {
            tunnel: Tunnel::Down {
                end: Some(End::Failed {
                    detail: "boom".into()
                })
            }
        }
        .to_line(),
        r#"{"event":"tunnel","tunnel":{"state":"down","end":{"cause":"failed","detail":"boom"}}}"#
    );
    let hello = Event::Hello {
        revision: HELPER_REVISION,
        program: None,
        tunnel: Tunnel::Down { end: None },
    };
    assert_eq!(
        serde_json::from_str::<Event>(&hello.to_line()).unwrap(),
        hello
    );
}

/// Every helper before the event protocol answers a line it cannot read
/// with a status reply, never with `Event::Hello`; the app installs its own
/// helper instead of reading that reply as anything.
#[test]
fn an_older_helpers_reply_is_no_event() {
    let reply = r#"{"ok":false,"state":"error","detail":"bad request: unknown variant `hello`","revision":9}"#;
    assert!(serde_json::from_str::<Event>(reply).is_err());
}

/// The helper accepts the listed commands only; anything else must be
/// refused instead of falling through to a default operation, and a start
/// carries the limits that end it.
#[test]
fn unknown_operations_empty_cookies_and_starts_without_limits_are_refused() {
    assert!(Command::from_line(r#"{"op":"reboot"}"#).is_err());
    assert!(Command::from_line(r#"{"op":"status"}"#).is_err());
    let start = |cookie: &str| {
        format!(
            r#"{{"op":"start","cookie":"{cookie}","idle":{}}}"#,
            serde_json::to_string(&limits()).unwrap()
        )
    };
    assert!(Command::from_line(&start("  ")).is_err());
    assert!(Command::from_line(r#"{"op":"start"}"#).is_err());
    assert!(Command::from_line(r#"{"op":"start","cookie":"MRHSession=a"}"#).is_err());
    assert!(Command::from_line(&start("MRHSession=a")).is_ok());
}

#[test]
fn cookie_with_a_line_break_is_refused() {
    assert_eq!(
        SessionCookie::new("a=b\nc=d"),
        Err(CookieError::ControlCharacter)
    );
}

#[test]
fn cookie_never_prints_its_value() {
    let cookie = SessionCookie::new("MRHSession=secret").unwrap();
    let rendered = format!(
        "{cookie:?} {:?}",
        Command::Start {
            cookie: cookie.clone(),
            idle: limits(),
        }
    );
    assert!(!rendered.contains("secret"));
}
