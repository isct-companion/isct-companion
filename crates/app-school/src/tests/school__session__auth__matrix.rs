use super::*;
use crate::session::auth::SchoolCredentials;
use app_infra::vault::test_support::MemoryVault;

#[test]
fn matrix_text_follows_the_editors_visual_row_order() {
    let service = SchoolAuthService::new(MemoryVault::default());
    assert!(service.matrix_text().is_err());
    // Row-major A1…J1, A2…: cell i holds the i-th letter, wrapping after Z.
    let matrix: String = (0..70u8).map(|i| (b'A' + i % 26) as char).collect();
    service
        .promote(
            SchoolAuthProfile::TokyoTech,
            &SchoolCredentials {
                username: "user".into(),
                password: "password".into(),
                otp_secret: String::new(),
                matrix: matrix.clone(),
            },
        )
        .unwrap();
    let text = service.matrix_text().unwrap();
    let rows = text.lines().collect::<Vec<_>>();
    assert_eq!(rows.len(), 7);
    assert!(rows.iter().all(|row| row.len() == 10));
    assert_eq!(rows[0], "ABCDEFGHIJ");
    assert_eq!(rows[6], "IJKLMNOPQR");

    // The copy pastes back as the same cells, lower case and tabs included.
    for pasted in [text.clone(), text.to_lowercase().replace('\n', "\t")] {
        assert_eq!(
            parse_matrix_text(&pasted).unwrap(),
            MatrixPaste {
                cells: matrix.clone(),
                order: MatrixOrder::Rows
            }
        );
    }
}

#[test]
fn titech_app_export_pastes_down_columns_and_bad_pastes_are_rejected() {
    // A titech-app export (random test data): a JSON array listing
    // A1…A7, then B1…B7, and so on.
    let export = "LCIVTBAQMCMJXLTIRNPLZIMLFZXHWCACIOGFNNMVOPLUNLIERRTYZUXIZCXCAOSPLMRSVI";
    let json =
        serde_json::to_string(&export.chars().map(String::from).collect::<Vec<_>>()).unwrap();
    let pasted = parse_matrix_text(&format!("{json}\n")).unwrap();
    assert_eq!(pasted.order, MatrixOrder::Columns);
    // The same card as printed: column A reads LCIVTBA from top to bottom.
    let card = [
        "LQTIWFLRZP",
        "CMIMCNUTCL",
        "ICRLANNYXM",
        "VMNFCMLZCR",
        "TJPZIVIUAS",
        "BXLXOOEXOV",
        "ALZHGPRISI",
    ];
    assert_eq!(pasted.cells, card.concat());

    let entries = |count: usize, entry: &str| serde_json::to_string(&vec![entry; count]).unwrap();
    for bad in [
        "A".repeat(69),
        "A".repeat(71),
        format!("{}-", "A".repeat(69)),
        format!("{}É", "A".repeat(69)),
        entries(69, "A"),
        entries(70, "AB"),
        entries(70, "1"),
    ] {
        assert!(parse_matrix_text(&bad).is_err(), "{bad:?}");
    }
}
