//! What a report or a closed popup changes in the record of the open views.
use super::*;

type Open = Views<&'static str, (), ()>;

fn page(browser: BrowserId<&'static str>, sequence: u64) -> PageId<&'static str> {
    PageId { browser, sequence }
}

#[test]
fn a_closed_popup_takes_the_ones_it_opened_and_leaves_its_siblings() {
    let mut views = Open::default();
    let view = views.open("site", "https://site.test/".into());
    let before = views.open_popup(view).unwrap();
    let closed = views.open_popup(view).unwrap();
    let child = views.open_popup(closed).unwrap();
    let after = views.open_popup(view).unwrap();
    let grandchild = views.open_popup(child).unwrap();

    assert_eq!(views.close_popup(closed), [closed, child, grandchild]);
    assert_eq!(views.opened_by(view), [before, after]);
    assert_eq!(views.get("site").unwrap().front().id(), after);
    assert!(views.close_popup(child).is_empty());
}

// A page started by a navigation that another replaced, and any report of a
// view closed since, say nothing of what the person sees now.
#[test]
fn a_report_from_before_a_view_moved_on_changes_nothing() {
    let mut views = Open::default();
    let closed = views.open("site", "https://site.test/".into());
    views.close(closed).unwrap();
    let view = views.open("site", "https://site.test/".into());
    assert!(!views.arrived(page(closed, 1), None, "https://site.test/old".into()));
    assert!(!views.history_changed(closed, History::default()));

    views.screen.bring_to_front(
        Some(Surface {
            site: "site",
            id: "surface".into(),
        }),
        crate::clock::now(),
    );
    views.sent(view, ActionId(1));
    views.sent(view, ActionId(2));
    let replaced = Some(ActionId(1));
    assert!(!views.arrived(page(view, 1), replaced, "https://site.test/1".into()));
    let state = views.get("site").unwrap();
    assert!(state.navigating());
    assert_eq!(state.main().page().url(), None);

    assert!(views.arrived(
        page(view, 1),
        Some(ActionId(2)),
        "https://site.test/2".into()
    ));
    assert!(views.settled(page(view, 1)));
    assert!(!views.settled(page(view, 2)));
}

// What a script reads or does belongs to the one document it was written for.
#[test]
fn a_script_counts_only_on_the_page_it_was_sent_to() {
    let (first, second) = ("https://site.test/1", "https://site.test/2");
    let url = |raw: &str| Url::parse(raw).unwrap();
    let mut views = Open::default();
    let view = views.open("site", first.into());
    views.screen.bring_to_front(
        Some(Surface {
            site: "site",
            id: "surface".into(),
        }),
        crate::clock::now(),
    );
    let (one, two) = (ActionId(1), ActionId(2));
    assert!(!views.evaluate(page(view, 1), one), "no page yet");
    views.arrived(page(view, 1), None, first.into());
    assert!(views.evaluate(page(view, 1), one));
    assert!(!views.evaluate(page(view, 1), two), "one owes its result");
    assert!(views.script_allowed(page(view, 1), one, &url(first)));
    assert!(!views.script_allowed(page(view, 1), one, &url(second)));
    assert!(!views.script_allowed(page(view, 1), two, &url(first)));

    // Under a cover, and with another page on its way, it waits.
    assert_eq!(views.cover("site", true), Some(view));
    assert!(!views.script_allowed(page(view, 1), one, &url(first)));
    // An answer that comes meanwhile does not count, yet frees the page.
    assert!(!views.script_ended(page(view, 1), one));
    assert_eq!(views.cover("site", false), Some(view));
    assert!(views.evaluate(page(view, 1), one));
    views.loading(view);
    assert!(!views.script_ended(page(view, 1), one));

    views.arrived(page(view, 2), None, second.into());
    assert!(!views.script_ended(page(view, 1), one));
    assert!(views.evaluate(page(view, 2), two));
    assert!(views.script_ended(page(view, 2), two));
    assert!(!views.script_ended(page(view, 2), two), "told once");
}
