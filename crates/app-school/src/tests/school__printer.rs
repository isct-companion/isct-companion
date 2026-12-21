use super::*;

// The status is one connect to the LPD port: a listener answers, a port
// nobody listens on does not, within the probe's bound.
#[tokio::test]
async fn the_probe_is_one_connect_to_the_lpd_port() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let open = listener.local_addr().unwrap();
    assert_eq!(probe_at(open, PROBE_TIMEOUT).await, PrinterReach::Reachable);

    // Bound, so no parallel test takes the port, and never listening.
    let held = tokio::net::TcpSocket::new_v4().unwrap();
    held.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let closed = held.local_addr().unwrap();
    let started = std::time::Instant::now();
    assert_eq!(
        probe_at(closed, Duration::from_millis(500)).await,
        PrinterReach::Unreachable
    );
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "bounded by its timeout"
    );
}

// Only a verified account name in the student-ID shape bills jobs; every
// other end says why there is no ID, and the setting reads it in this shape.
#[test]
fn the_student_id_comes_only_from_a_verified_account_name() {
    assert_eq!(
        PrinterAccount::of(Ok("24m12345".into())),
        PrinterAccount::Ready {
            student_id: "24M12345".into()
        }
    );
    assert_eq!(
        PrinterAccount::of(Ok(" 23D00001 ".into())).student(),
        StudentId::parse("23D00001")
    );
    assert_eq!(
        PrinterAccount::of(Ok("staff.member".into())),
        PrinterAccount::NotStudentId
    );
    assert_eq!(
        PrinterAccount::of(Err(WebStop::NotConfigured)),
        PrinterAccount::NotConnected
    );
    for stop in [WebStop::Rejected, WebStop::NeedsWeb] {
        assert_eq!(
            PrinterAccount::of(Err(stop)),
            PrinterAccount::NeedsAttention
        );
    }
    for stop in [
        WebStop::Unreachable,
        WebStop::Storage,
        WebStop::Stale,
        WebStop::Unsupported,
    ] {
        let account = PrinterAccount::of(Err(stop));
        assert_eq!(account, PrinterAccount::Unverified);
        assert_eq!(account.student(), None);
    }
    let status = serde_json::to_value(CampusPrinterStatus {
        account: PrinterAccount::of(Ok("24B12345".into())),
        reach: PrinterReach::Unreachable,
        #[cfg(any(target_os = "macos", windows))]
        installed: false,
    })
    .unwrap();
    assert_eq!(
        status["account"],
        serde_json::json!({ "kind": "ready", "studentId": "24B12345" })
    );
    assert_eq!(status["reach"], "unreachable");
    #[cfg(any(target_os = "macos", windows))]
    assert_eq!(status["installed"], false);
}

// Every shell words a print's end from this one mapping: each key must have
// copy in every catalog, and each value it passes must have a placeholder
// there, or the person reads a raw key or `{{printed}}`. A count of zero
// accepted copies has its own wording.
#[test]
#[cfg(any(windows, target_os = "android", target_os = "ios"))]
fn every_outcome_message_has_copy_with_its_placeholders() {
    let catalogs = [
        include_str!("../../../../resources/locales/en.json"),
        include_str!("../../../../resources/locales/ja.json"),
        include_str!("../../../../resources/locales/zh.json"),
    ]
    .map(|raw| serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(raw).unwrap());
    let accounts = [
        PrinterAccount::NotConnected,
        PrinterAccount::NotStudentId,
        PrinterAccount::NeedsAttention,
        PrinterAccount::Unverified,
    ];
    let mut outcomes: Vec<_> = accounts
        .into_iter()
        .map(|account| CampusPrintOutcome::Account { account })
        .collect();
    for printed in [0, 2] {
        outcomes.extend([
            CampusPrintOutcome::Unreachable { printed },
            CampusPrintOutcome::NotPrinted { printed },
            CampusPrintOutcome::Uncertain { printed },
        ]);
    }
    outcomes.extend([
        CampusPrintOutcome::Printed { copies: 2 },
        CampusPrintOutcome::NotPrintable,
        CampusPrintOutcome::InvalidCopies,
        CampusPrintOutcome::TooLarge,
        CampusPrintOutcome::PagesNotSelectable,
    ]);
    for outcome in &outcomes {
        let message = outcome.message();
        for catalog in &catalogs {
            let copy = catalog[message.key].as_str().unwrap();
            for name in message.args.keys() {
                assert!(copy.contains(&format!("{{{{{name}}}}}")), "{copy}");
            }
        }
    }
    let none = CampusPrintOutcome::Uncertain { printed: 0 }.message();
    let some = CampusPrintOutcome::Uncertain { printed: 2 }.message();
    assert_ne!(none.key, some.key);
    assert_eq!(some.args.get("printed"), Some(&2));
}

// Sends go one at a time: a send waits while another holds the turn, and
// then runs (here to a port that refuses, so it ends unreachable).
#[tokio::test]
#[cfg(any(windows, target_os = "android", target_os = "ios"))]
async fn a_send_waits_for_the_one_before_it() {
    let held = tokio::net::TcpSocket::new_v4().unwrap();
    held.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let refusing = held.local_addr().unwrap();
    let turn = std::sync::Arc::new(tokio::sync::Mutex::new(()));
    let earlier = turn.clone().lock_owned().await;
    let send = tokio::spawn(send_in_turn(
        turn,
        refusing,
        StudentId::parse("24B12345").unwrap(),
        bytes::Bytes::from_static(b"%PDF-1.7 body"),
        "report".into(),
        PrintOptions {
            copies: 1,
            settings: CAPABILITIES.defaults,
        },
    ));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!send.is_finished(), "sent while another send held the turn");
    drop(earlier);
    assert_eq!(
        send.await.unwrap(),
        CampusPrintOutcome::Unreachable { printed: 0 }
    );
}

// Editing a field and tapping thumbnails must select the same physical pages.
#[test]
fn choosing_pages_and_toggling_thumbnails_share_the_print_selection() {
    use super::selection::selection;
    let selected = selection(5, Some("3，1–2、2".into()), Some(5), true);
    assert_eq!(selected.text.as_deref(), Some("1-3, 5"));
    assert_eq!(selected.pages, Some(vec![1, 2, 3, 5]));
    assert_eq!(selected.sheets, 2);
    let all = selection(5, selected.text, Some(4), false);
    assert_eq!(
        (all.text.as_deref(), all.pages, all.sheets),
        (None, Some(vec![]), 5)
    );
    // Out of all pages a tap takes one; out of none it adds one.
    let fewer = selection(5, all.text, Some(2), false);
    assert_eq!(
        (fewer.text.as_deref(), fewer.pages),
        (Some("1, 3-5"), Some(vec![1, 3, 4, 5]))
    );
    let first = selection(5, Some(String::new()), Some(2), false);
    assert_eq!(
        (first.text.as_deref(), first.pages),
        (Some("2"), Some(vec![2]))
    );
    for field in ["", "+2", "4-2", "1-6", "1-2-3"] {
        assert_eq!(selection(5, Some(field.into()), None, false).pages, None);
    }
}

// Turning a photo turns the sheet as well. An explicit paper flip must still
// fit the whole rotated photo between the printable edges, without stretching.
#[test]
fn a_rotated_photo_fits_the_chosen_sheet_orientation() {
    let letter = (21590, 27940);
    let layout = |turns, flip| image::layout(letter, 423, 800.0, 400.0, turns, flip).unwrap();
    let initial = layout(0, false);
    let rotated = layout(1, false);
    assert!(initial.page_width > initial.page_height);
    assert_eq!(
        (rotated.page_width, rotated.page_height),
        (initial.page_height, initial.page_width)
    );
    let flipped = layout(1, true);
    assert_eq!(
        (flipped.page_width, flipped.page_height),
        (initial.page_width, initial.page_height)
    );
    let width = f64::from(flipped.page_width) - 2.0 * flipped.inset_x;
    let height = f64::from(flipped.page_height) - 2.0 * flipped.inset_y;
    assert!((height / width - 2.0).abs() < 1e-9);
    // On landscape Letter the portrait photo is limited by the vertical margin (4.23 mm).
    assert!((flipped.inset_y - 4.23 * 72.0 / 25.4).abs() < 1e-9);
}
