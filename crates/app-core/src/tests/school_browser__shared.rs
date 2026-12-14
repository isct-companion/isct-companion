//! Which views the shared identity provider session lets Core reopen, or must
//! leave alone (`p4jdj5`).
use super::*;

const SECOND_FACTOR: &str = "https://isct.ex-tic.com/auth/session/second_factor";
const LMS_PAGE: &str = "https://lms.s.isct.ac.jp/2025/my/";

fn seat(site: SchoolSite, generation: u64, url: &str) -> Seat {
    Seat {
        browser: BrowserId { site, generation },
        url: Url::parse(url).unwrap(),
        hold: false,
        spent: false,
        offer: false,
        shown: false,
        busy: false,
        #[cfg(feature = "web-cookie-records")]
        hopped: false,
    }
}

// A new shared identity reopens the account's other views left on the
// provider's sign-in page, never the one that brought it, one Core is
// signing in, or one where the person signs in by hand: after "Cancel, I'll
// sign in myself", or on screen with the button once the automatic recovery
// was used. While such a view exists, Core writes no identity for the
// account; the person's own view does not hold itself back.
#[test]
fn a_new_identity_reopens_views_left_on_the_sign_in_page_but_not_a_sign_in_by_hand() {
    let lms = seat(SchoolSite::ScienceLms, 1, SECOND_FACTOR);
    let portal = seat(SchoolSite::SciencePortal, 2, SECOND_FACTOR);
    let mut busy = seat(SchoolSite::ScienceLms, 3, SECOND_FACTOR);
    busy.busy = true;
    let signed_in = seat(SchoolSite::ScienceLms, 4, LMS_PAGE);
    let seats = vec![lms.clone(), portal.clone(), busy, signed_in];
    assert_eq!(to_reopen(&seats, Some(lms.browser)), vec![portal.browser]);
    assert!(!by_hand(&seats, None));

    let mut held = portal.clone();
    (held.hold, held.shown) = (true, true);
    let mut button = portal.clone();
    (button.offer, button.spent, button.shown) = (true, true, true);
    let mut hidden = button.clone();
    hidden.shown = false;
    for (manual, expected) in [(held, true), (button, true), (hidden, false)] {
        let seats = vec![lms.clone(), manual.clone()];
        assert_eq!(by_hand(&seats, None), expected, "{manual:?}");
        assert!(!by_hand(&seats, Some(manual.browser)));
        assert_eq!(
            to_reopen(&seats, Some(lms.browser)).is_empty(),
            expected,
            "{manual:?}"
        );
    }
}
