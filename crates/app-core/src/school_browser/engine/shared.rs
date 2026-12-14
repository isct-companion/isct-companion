//! The identity provider's one session, shared by all views of an account
//! (`p4jdj5`). Extic's `_exgen_idp_session` keeps its name before the
//! password, after it and once signed in, and holds both the sign-in's
//! progress and where it returns to: one view finishing a sign-in moves every
//! other view's half-done form on (a code form then fails with 422), and a
//! view that loads later takes over the return target.
//!
//! So the engine:
//! - reads cookies back, where Core keeps them, only from views on a
//!   signed-in school page, and lets an identity in only when one just landed
//!   (`harvest`);
//! - once the shared identity changed (Core wrote one, or a view landed
//!   signed in), reopens, one at a time and with a GET to each one's own
//!   target, the account's other views left on the provider's sign-in page,
//!   unless the person signs in there by hand (`reopen_stuck`);
//! - writes no identity for an account while the person signs in by hand in
//!   one of its views, except for their own Reload (`by_hand`).

use super::*;
#[cfg(feature = "web-cookie-records")]
use crate::school_session::Harvest;
use operation::signed_in_page;
use std::time::Duration;

/// The longest a reopened view is waited for before the next one opens.
const REOPEN_WAIT: Duration = Duration::from_secs(15);

/// One view or popup of an account, as the shared-session rules see it.
#[derive(Clone, Debug)]
pub(super) struct Seat {
    pub(super) browser: BrowserId,
    pub(super) url: Url,
    /// The person brought its sign-in page about, or chose "Cancel, I'll
    /// sign in myself" (`Visit::hold`).
    pub(super) hold: bool,
    /// Its one automatic recovery was used.
    pub(super) spent: bool,
    /// Its sign-in page offers the saved account's sign-in button.
    pub(super) offer: bool,
    /// The person sees it.
    pub(super) shown: bool,
    /// A web operation runs for it.
    pub(super) busy: bool,
    /// It went through the identity provider since its last site page.
    #[cfg(feature = "web-cookie-records")]
    pub(super) hopped: bool,
}

impl Seat {
    /// The person signs in by hand here: a sign-in page on screen that Core's
    /// recovery leaves to them (held, or spent with the button). A view left
    /// behind holds nothing back.
    pub(super) fn by_hand(&self) -> bool {
        is_sign_in_page(&self.url)
            && !self.busy
            && self.shown
            && (self.hold || (self.offer && self.spent))
    }

    /// Left on the identity provider's sign-in page with nobody signing in:
    /// a new shared identity reopens it.
    pub(super) fn stuck(&self) -> bool {
        is_identity_login(&self.url) && !self.busy && !self.by_hand()
    }

    /// On a signed-in school page: the site cookies it gets are a session.
    #[cfg(feature = "web-cookie-records")]
    pub(super) fn signed_in(&self) -> bool {
        !self.hopped && signed_in_page(self.browser.site, &self.url)
    }
}

/// The views of `seats` a new shared identity reopens, in order, `except`
/// the one that brought it.
pub(super) fn to_reopen(seats: &[Seat], except: Option<BrowserId>) -> Vec<BrowserId> {
    seats
        .iter()
        .filter(|seat| Some(seat.browser) != except && seat.stuck())
        .map(|seat| seat.browser)
        .collect()
}

/// Whether the person signs in by hand in a seat other than `except`.
pub(super) fn by_hand(seats: &[Seat], except: Option<BrowserId>) -> bool {
    seats
        .iter()
        .any(|seat| Some(seat.browser) != except && seat.by_hand())
}

/// The pages of `seats` on a signed-in school page.
#[cfg(feature = "web-cookie-records")]
pub(super) fn signed_in_pages(seats: &[Seat]) -> Vec<Url> {
    seats
        .iter()
        .filter(|seat| seat.signed_in())
        .map(|seat| seat.url.clone())
        .collect()
}

impl State {
    /// Every view and popup of `profile`'s account that shows a page.
    pub(super) fn seats(&self, profile: SchoolAuthProfile) -> Vec<Seat> {
        let mut seats = Vec::new();
        for (site, view) in &self.views {
            if site_profile(*site) != Some(profile) {
                continue;
            }
            let browsers = std::iter::once(view.id).chain(view.popups.iter().map(|popup| popup.id));
            for browser in browsers {
                let Some(url) = self
                    .known_url(browser)
                    .and_then(|url| Url::parse(&url).ok())
                else {
                    continue;
                };
                let visit = self.visit(browser).cloned().unwrap_or_default();
                seats.push(Seat {
                    browser,
                    url,
                    hold: visit.held(),
                    spent: visit.spent(),
                    offer: visit.offer,
                    shown: self.shown(browser),
                    busy: view.op.as_ref().is_some_and(|op| op.browser == browser),
                    #[cfg(feature = "web-cookie-records")]
                    hopped: visit.hopped,
                });
            }
        }
        seats
    }

    /// Where the person's own page goes on a reopen, with the moment it is
    /// waited from: its last page and whether it failed.
    fn page_mark(&self, browser: BrowserId) -> Option<(u64, bool)> {
        let view = self.views.get(&browser.site)?;
        if view.id == browser {
            return Some((view.last_page, view.failure.is_some()));
        }
        view.popups
            .iter()
            .find(|popup| popup.id == browser)
            .map(|popup| (popup.last_page, popup.failure.is_some()))
    }
}

impl Inner {
    /// Whether Core may not write `profile`'s identity into the web now: the
    /// person signs in by hand in one of its views other than `except`.
    pub(super) fn signing_in_by_hand(
        &self,
        profile: SchoolAuthProfile,
        except: Option<BrowserId>,
    ) -> bool {
        self.state
            .with(|state| by_hand(&state.seats(profile), except))
    }

    /// Tells the sessions which accounts the person signs in by hand for now,
    /// as that changes (`d/p4jdj5` ⑤): a sign-in page on screen that Core's
    /// recovery left to them, while the app is in sight. An app sent to the
    /// background releases it, so a sign-in page left open never stops
    /// sync. Called after every change that can move it: a page published,
    /// the site on screen, the app's sight.
    pub(super) fn tell_by_hand(&self) {
        let told: Vec<(SchoolAuthProfile, bool)> = self.state.with(|state| {
            [SchoolAuthProfile::Science, SchoolAuthProfile::TokyoTech]
                .into_iter()
                .filter_map(|profile| {
                    let now = !state.app_away && by_hand(&state.seats(profile), None);
                    let changed = if now {
                        state.by_hand.insert(profile)
                    } else {
                        state.by_hand.remove(&profile)
                    };
                    changed.then_some((profile, now))
                })
                .collect()
        });
        for (profile, by_hand) in told {
            self.sessions.signing_in_by_hand(profile, by_hand);
        }
    }

    /// Reads the web's cookies back for each of `profiles`, from its views
    /// on a signed-in page; `landed` lets the identity in (a page of that
    /// account just landed signed in). An account with no such view and no
    /// landing is left out.
    #[cfg(feature = "web-cookie-records")]
    pub(super) fn harvest(&self, profiles: Vec<SchoolAuthProfile>, landed: bool) {
        if !self.sessions.seeds_web() {
            return;
        }
        let asked: Vec<(SchoolAuthProfile, Harvest)> = self.state.with(|state| {
            profiles
                .into_iter()
                .map(|profile| {
                    let pages = signed_in_pages(&state.seats(profile));
                    (profile, Harvest { landed, pages })
                })
                .filter(|(_, why)| why.landed || !why.pages.is_empty())
                .collect()
        });
        if asked.is_empty() {
            return;
        }
        let sessions = self.sessions.clone();
        self.tasks.spawn_on(&self.runtime, async move {
            sessions.harvest(asked).await;
        });
    }

    /// The shared identity of `profile` changed: reopens its other views left
    /// on the provider's sign-in page, one at a time, each with a GET to its
    /// own target, waiting for one's page (at most `REOPEN_WAIT`) before the
    /// next. One reopen pass runs at a time; a later one looks again.
    pub(super) fn reopen_stuck(
        self: &Arc<Self>,
        profile: SchoolAuthProfile,
        except: Option<BrowserId>,
    ) {
        let inner = self.clone();
        self.tasks.spawn_on(&self.runtime, async move {
            let _turn = inner.reopen_turn.lock().await;
            let mut done = Vec::new();
            loop {
                let next = inner.state.with(|state| {
                    let browser = to_reopen(&state.seats(profile), except)
                        .into_iter()
                        .find(|browser| !done.contains(browser))?;
                    let target = state.visit(browser)?.reopen(browser.site)?;
                    Some((browser, target, state.page_mark(browser)))
                });
                let Some((browser, target, mark)) = next else {
                    break;
                };
                done.push(browser);
                let mut moved = inner.page_moves.subscribe();
                log::info!(target: "app_core::school_browser", "reopening {:?} on the sign-in page after a new identity host={} path={}", browser.site, target.host_str().unwrap_or("-"), bare_path(&target));
                if inner
                    .dispatch(browser, BrowserAction::Navigate(target))
                    .is_err()
                {
                    continue;
                }
                let _ = tokio::time::timeout(REOPEN_WAIT, async {
                    while moved.changed().await.is_ok() {
                        if inner.state.with(|state| state.page_mark(browser)) != mark {
                            break;
                        }
                    }
                })
                .await;
            }
        });
    }

    /// A finished sign-in landed `browser` on another site's portal page
    /// (`operation::misdirected`): opens its own `target` with a GET. A web
    /// operation waiting for the view's landing waits for this page instead,
    /// as the navigation it sent.
    pub(super) fn reroute(&self, browser: BrowserId, target: Url) {
        log::info!(target: "app_core::school_browser", "{:?} landed on the portal after a sign-in; reopening host={} path={}", browser.site, target.host_str().unwrap_or("-"), bare_path(&target));
        let op = self.state.with(|state| {
            state
                .views
                .get(&browser.site)
                .and_then(|view| view.op.as_ref())
                .filter(|op| op.browser == browser)
                .map(WebOp::id)
        });
        self.navigate_for(browser, target, op);
    }

    /// A page of `browser` just ended a sign-in (`Visit::signs_in`): the
    /// store holds a session the school accepted, and the account's views
    /// left on the sign-in page can open now.
    pub(super) fn signed_in(self: &Arc<Self>, browser: BrowserId) {
        let Some(profile) = site_profile(browser.site) else {
            return;
        };
        #[cfg(feature = "web-cookie-records")]
        self.harvest(vec![profile], true);
        self.reopen_stuck(profile, Some(browser));
    }

    /// A page of `browser` arrived at `url`: on a signed-in school page, a
    /// refusal the person got past there goes
    /// (`SchoolSessions::passed_on_web`).
    pub(super) fn arrived(&self, browser: BrowserId, url: &Url) {
        let Some(profile) =
            site_profile(browser.site).filter(|_| signed_in_page(browser.site, url))
        else {
            return;
        };
        let (sessions, url) = (self.sessions.clone(), url.clone());
        self.tasks.spawn_on(&self.runtime, async move {
            sessions.passed_on_web(profile, &url).await;
        });
    }

    /// A view's page arrived or failed: a reopen waiting for it looks.
    pub(super) fn page_moved(&self) {
        self.page_moves.send_modify(|moves| *moves += 1);
    }
}

#[cfg(test)]
#[path = "../../tests/school_browser__shared.rs"]
mod tests;
