//! Signing in by hand, apart from the resident views. All views of an
//! account share the identity provider's one session, so a sign-in typed into
//! one of them is moved on, and sent elsewhere, by whatever another view or
//! Core does meanwhile (`shared`). The person signs in in a view with a store
//! of its own instead, which takes the place of every site of the account
//! until it is done.
//!
//! It opens where a page is the person's to sign in on: "Sign in manually",
//! or an identity provider's page Core does not sign in on (`hand_over`), an
//! App OTP setup's included.
//! Going to another site of the account meanwhile shows it again and only
//! moves where it ends (`HandSignIn::asked`). Once the provider's portal
//! arrives, Core checks the identity the store holds, makes it the account's,
//! writes it into the resident views' store and opens the page asked for
//! under the panel; then the view goes, and its store with it. Back and
//! "Cancel" end it with nothing kept, and the panel says why a sign-in is
//! needed.

use super::*;
use crate::school::session::SchoolSessionState;
use operation::signed_in_page;
use std::time::Duration;

/// The longest the page asked for is waited for before the view goes.
const ARRIVE_WAIT: Duration = Duration::from_secs(30);
/// The platform answers a read of the view's cookies well within it.
const READ_WAIT: Duration = Duration::from_secs(10);

/// An account's sign-in by hand.
pub(super) struct HandSignIn {
    id: BrowserId,
    last_page: u64,
    url: Option<String>,
    history: History,
    failure: Option<SchoolWebFailure>,
    /// The site in front and where it is going: what opens in the end.
    asked: (SchoolSite, Url),
    /// The panel it took the place of, which Cancel brings back.
    stopped: SchoolWebProblem,
    /// The saved account could sign in instead (`SchoolWebPage::sign_in`).
    offer: bool,
    /// The school accepted the person; Core is taking the identity over.
    taking: bool,
}

/// The portal the identity provider itself hosts: it opens for a signed-in
/// person whatever the account's other sites do.
fn portal(profile: SchoolAuthProfile) -> SchoolSite {
    match profile {
        SchoolAuthProfile::Science => SchoolSite::SciencePortal,
        SchoolAuthProfile::TokyoTech => SchoolSite::TokyoPortal,
    }
}

/// The addresses whose cookies are the identity of `site`'s account, for a
/// store that is read one address at a time (Android's).
#[cfg(not(feature = "volatile-web-sessions"))]
pub fn identity_pages(site: SchoolSite) -> &'static [&'static str] {
    site_profile(site).map_or(&[], crate::school::session::identity_pages)
}

impl State {
    pub(super) fn hand(&self, site: SchoolSite) -> Option<&HandSignIn> {
        self.hand_sign_ins.get(&site_profile(site)?)
    }

    fn hand_mut(&mut self, browser: BrowserId) -> Option<&mut HandSignIn> {
        self.hand_sign_ins
            .values_mut()
            .find(|hand| hand.id == browser)
    }

    pub(super) fn is_hand(&self, browser: BrowserId) -> bool {
        self.hand_sign_ins.values().any(|hand| hand.id == browser)
    }

    /// Whether `browser` is the sign-in the person sees, and may ask them
    /// for something.
    pub(super) fn hand_shown(&self, browser: BrowserId) -> bool {
        self.browsing()
            .and_then(|site| self.hand(site))
            .is_some_and(|hand| hand.id == browser && !hand.taking)
    }

    /// Whether the page in front of `site` is the identity provider's, with
    /// nothing of Core's running or left to say.
    fn awaits_person(&self, site: SchoolSite) -> bool {
        self.views
            .get(&site)
            .is_some_and(|view| view.op.is_none() && view.problem.is_none())
            && self.on_identity_login(site)
    }

    /// Whether `site` has no page but the identity provider's: it shows that
    /// one, or none yet.
    fn unsigned(&self, site: SchoolSite) -> bool {
        self.on_identity_login(site)
            || self
                .views
                .get(&site)
                .is_some_and(|view| view.last_page == 0)
    }

    fn on_identity_login(&self, site: SchoolSite) -> bool {
        self.front(site)
            .and_then(|front| Url::parse(&self.known_url(front)?).ok())
            .is_some_and(|url| is_identity_login(&url))
    }
}

impl HandSignIn {
    /// An App OTP setup it is for has its own line, whose Cancel ends both.
    pub(super) fn show(&self, page: &mut SchoolWebPage, enrolling: bool) {
        page.by_hand = !enrolling;
        page.url = self.url.clone();
        page.notice = self.failure.clone();
        if self.taking {
            page.access = Some(SchoolWebAccess::SigningIn);
            return;
        }
        // Back leaves the sign-in at the start of its history.
        page.back = true;
        page.forward = self.history.forward;
        page.sign_in = self.offer;
    }
}

impl SchoolBrowserEngine {
    /// `site` while its account is being signed in by hand: the sign-in is
    /// in front, and ends on what `entry` asks for.
    pub(super) fn open_by_hand(
        &self,
        site: SchoolSite,
        surface: &str,
        entry: &SchoolWebEntry,
    ) -> Result<Option<SchoolWebResult>, SchoolBrowserError> {
        let Some((presenter, own)) = self.0.state.with(|state| {
            let hand = state.hand(site)?;
            let presenter = state.views.get(&site).and_then(|v| v.presenter.clone());
            let own = if hand.asked.0 == site {
                Some(hand.asked.1.clone())
            } else {
                state
                    .front(site)
                    .and_then(|front| state.visit(front)?.reopen(site))
            };
            Some((presenter, own))
        }) else {
            return Ok(None);
        };
        let target = entry_target(entry.clone(), presenter.as_deref(), surface, site)
            .or_else(|| own.map(String::from))
            .or_else(|| self.restored_target(site))
            .unwrap_or_else(|| site.start_url().to_string());
        let url = interactive_url(&target)?;
        self.present(site, surface)?;
        self.0.hand_goes_to(site, url);
        self.0.publish_page(site);
        Ok(Some(SchoolWebResult {
            site,
            url: target,
            phase: "navigationDispatched",
        }))
    }

    /// An address typed over the sign-in is where it ends; a failed page's
    /// Retry loads again.
    pub(super) fn navigate_by_hand(
        &self,
        site: SchoolSite,
        url: &Url,
    ) -> Result<bool, SchoolBrowserError> {
        let failed = self.0.state.with(|state| {
            let hand = state.hand(site)?;
            Some((hand.id, hand.failure.is_some()))
        });
        match failed {
            None => return Ok(false),
            Some((id, true)) => {
                self.dispatch(id, BrowserAction::Navigate(url.clone()))?;
            }
            Some((_, false)) => self.0.hand_goes_to(site, url.clone()),
        }
        Ok(true)
    }

    /// Reload over the sign-in: the saved account signs in instead (answers
    /// `false`: the resident view takes the Reload), or the sign-in starts
    /// over.
    pub(super) fn reload_by_hand(&self, site: SchoolSite) -> Result<bool, SchoolBrowserError> {
        let Some((id, taking, offer, asked)) = self.0.state.with(|state| {
            let hand = state.hand(site)?;
            Some((hand.id, hand.taking, hand.offer, hand.asked.1.clone()))
        }) else {
            return Ok(false);
        };
        if taking {
            return Ok(true);
        }
        if offer {
            self.0.end_hand(id, true);
            self.resident(site, &asked)?;
            return Ok(false);
        }
        let start = interactive_url(portal_of(site).start_url())?;
        self.dispatch(id, BrowserAction::Navigate(start))?;
        Ok(true)
    }

    /// Steps the sign-in through its own history; Back at its start leaves
    /// it. `None`: no sign-in is in front of `site`.
    pub(super) fn step_by_hand(
        &self,
        site: SchoolSite,
        back: bool,
    ) -> Result<Option<bool>, SchoolBrowserError> {
        let Some((id, taking, history)) = self.0.state.with(|state| {
            let hand = state.hand(site)?;
            Some((hand.id, hand.taking, hand.history))
        }) else {
            return Ok(None);
        };
        if taking || (!back && !history.forward) {
            return Ok(Some(false));
        }
        if !back {
            self.dispatch(id, BrowserAction::GoForward)?;
        } else if history.back {
            self.dispatch(id, BrowserAction::GoBack)?;
        } else {
            self.cancel_hand(id, true);
        }
        Ok(Some(true))
    }

    /// "Cancel" over the sign-in of `site`'s account.
    pub(super) fn close_by_hand(&self, site: SchoolSite) -> bool {
        let id = self
            .0
            .state
            .with(|state| state.hand(site).filter(|hand| !hand.taking).map(|h| h.id));
        id.is_some_and(|id| {
            self.cancel_hand(id, true);
            true
        })
    }

    /// The person left the sign-in, or (`dispose` false) the host lost its
    /// view. A page still waiting for one gets its panel back.
    pub(super) fn cancel_hand(&self, id: BrowserId, dispose: bool) {
        let Some(hand) = self.0.end_hand(id, dispose) else {
            return;
        };
        let (site, url) = hand.asked;
        if self.0.state.with(|state| state.enrolling(site)) {
            self.0.leave_otp();
        }
        if self.0.state.with(|state| state.browsing()) != Some(site) {
            return;
        }
        if self.resident(site, &url).is_ok() {
            self.0.state.with(|state| {
                let waits = state.unsigned(site);
                if let Some(view) = state.views.get_mut(&site).filter(|_| waits) {
                    view.problem = Some(hand.stopped);
                }
            });
        }
        self.0.publish_page(site);
    }

    /// `site`'s resident view, going to `url`.
    fn resident(&self, site: SchoolSite, url: &Url) -> Result<BrowserId, SchoolBrowserError> {
        let blank = Url::parse("about:blank")
            .map_err(|_| SchoolBrowserError::InvalidInput("Web URL is invalid.".into()))?;
        let browser = self.ensure_browser(site, blank)?;
        self.0.state.with(|state| {
            if let Some(visit) = state.visit_mut(browser) {
                visit.ask(url);
            }
        });
        Ok(browser)
    }

    /// Opens the page the sign-in ends on in its resident view, and waits
    /// for it. The person may go to another site of the account meanwhile,
    /// which then opens too. Answers the last view opened.
    async fn arrive(&self, profile: SchoolAuthProfile, id: BrowserId) -> Option<BrowserId> {
        let mut shown = None;
        loop {
            let asked = self.0.state.with(|state| {
                let front = state.browsing();
                let hand = state.hand_mut(id)?;
                (front == Some(hand.asked.0)).then(|| hand.asked.clone())
            });
            let Some((site, url)) =
                asked.filter(|asked| shown.as_ref().is_none_or(|(_, last)| last != asked))
            else {
                break;
            };
            let Ok(browser) = self.resident(site, &url) else {
                break;
            };
            self.0.close_popups(site);
            let mut moved = self.0.page_moves.subscribe();
            self.0.start(site, browser, profile, Start::Go(url.clone()));
            let _ = tokio::time::timeout(ARRIVE_WAIT, async {
                while self
                    .0
                    .state
                    .with(|state| state.views.get(&site).is_some_and(|view| view.op.is_some()))
                {
                    if moved.changed().await.is_err() {
                        break;
                    }
                }
            })
            .await;
            shown = Some((browser, (site, url)));
        }
        shown.map(|(browser, _)| browser)
    }
}

fn portal_of(site: SchoolSite) -> SchoolSite {
    site_profile(site).map_or(site, portal)
}

impl Inner {
    /// The identity provider's page in front of `site` is the person's: they
    /// sign in apart from it.
    pub(super) fn hand_over(&self, site: SchoolSite) {
        let theirs = self
            .state
            .with(|state| state.browsing() == Some(site) && state.awaits_person(site));
        if theirs {
            self.sign_in_by_hand(site, None);
        }
    }

    /// Opens the sign-in of `site`'s account in the place of its sites, over
    /// a page that waits for one. `stopped` is the panel it was asked from.
    pub(super) fn sign_in_by_hand(
        &self,
        site: SchoolSite,
        stopped: Option<SchoolWebProblem>,
    ) -> bool {
        let Some(profile) = site_profile(site).filter(|_| self.sessions.seeds_web()) else {
            return false;
        };
        let session = self.sessions.snapshot().profile(profile).clone();
        let offer = !session.sign_out_pending
            && matches!(
                session.state,
                SchoolSessionState::Normal
                    | SchoolSessionState::SigningIn
                    | SchoolSessionState::Unavailable
            );
        let Ok(start) = Url::parse(portal(profile).start_url()) else {
            return false;
        };
        let id = BrowserId {
            site: portal(profile),
            generation: self.next_generation.fetch_add(1, Ordering::Relaxed),
        };
        let opened = self.state.with(|state| {
            if state.hand_sign_ins.contains_key(&profile) || !state.unsigned(site) {
                return None;
            }
            let asked = state.visit(state.front(site)?)?.reopen(site)?;
            // An App OTP setup is for the person to sign in themselves.
            let offer = offer && !state.enrolling(site);
            state.hand_sign_ins.insert(
                profile,
                HandSignIn {
                    id,
                    last_page: 0,
                    url: None,
                    history: History::default(),
                    failure: None,
                    asked: (site, asked),
                    stopped: stopped.unwrap_or(SchoolWebProblem::StillSignIn),
                    offer,
                    taking: false,
                },
            );
            Some(())
        });
        if opened.is_none() {
            return false;
        }
        let over = SchoolSite::ALL
            .into_iter()
            .filter(|site| site_profile(*site) == Some(profile))
            .collect();
        if let Err(error) = self.browser.ensure_apart(id, start, over) {
            log::warn!(target: "app_core::school_browser", "no view to sign in by hand in: {error}");
            self.end_hand(id, false);
            return false;
        }
        log::info!(target: "app_core::school_browser", "signing in by hand apart from {site:?} profile={profile:?}");
        self.publish_page(site);
        true
    }

    /// The sign-in ends on `url` of `site`. Elsewhere than on the portal
    /// nothing would go on with the App OTP setup it was for.
    fn hand_goes_to(&self, site: SchoolSite, url: Url) {
        let leaves_setup = self.state.with(|state| {
            let hand = site_profile(site).and_then(|p| state.hand_sign_ins.get_mut(&p))?;
            hand.asked = (site, url);
            let portal = hand.id.site;
            Some(site != portal && state.enrolling(portal))
        });
        if leaves_setup == Some(true) {
            self.leave_otp();
        }
    }

    /// Forgets the sign-in `id`; `dispose` also closes its view, whose store
    /// goes with it.
    pub(super) fn end_hand(&self, id: BrowserId, dispose: bool) -> Option<HandSignIn> {
        let ended = self.state.with(|state| {
            let profile = *state
                .hand_sign_ins
                .iter()
                .find(|(_, hand)| hand.id == id)?
                .0;
            state.hand_sign_ins.remove(&profile)
        })?;
        if dispose {
            let _ = self.browser.dispose(id);
        }
        Some(ended)
    }

    /// A sign-out or reset ends every sign-in, whosever it was.
    pub(super) fn end_hands(&self) {
        let ids = self.state.with(|state| {
            let hands = state.hand_sign_ins.values();
            hands.map(|hand| hand.id).collect::<Vec<_>>()
        });
        for id in ids {
            self.end_hand(id, true);
        }
    }

    /// Tells the app the sign-in `id` changed, where it is in front.
    fn publish_hand(&self, id: BrowserId) {
        let front = self.state.with(|state| {
            let site = state.browsing()?;
            (state.hand(site)?.id == id).then_some(site)
        });
        if let Some(site) = front {
            self.publish_page(site);
        }
    }

    pub(super) fn hand_history(&self, id: BrowserId, history: History) {
        self.state.with(|state| {
            if let Some(hand) = state.hand_mut(id) {
                hand.history = history;
            }
        });
        self.publish_hand(id);
    }

    pub(super) fn hand_failed(&self, page: PageId, failure: SchoolWebFailure) {
        self.state.with(|state| {
            if let Some(hand) = state
                .hand_mut(page.browser)
                .filter(|hand| page.sequence > hand.last_page)
            {
                hand.last_page = page.sequence;
                hand.failure = Some(failure);
            }
        });
        self.publish_hand(page.browser);
    }

    /// A page of the sign-in arrived: past the provider's own steps, the
    /// school accepted the person.
    pub(super) fn hand_loaded(self: &Arc<Self>, event: PageLoaded) {
        let id = event.page.browser;
        let accepted = self.state.with(|state| {
            let hand = state
                .hand_mut(id)
                .filter(|hand| event.page.sequence > hand.last_page)?;
            hand.last_page = event.page.sequence;
            hand.url = browsing_url(event.url.as_str());
            hand.failure = None;
            let accepted = !hand.taking && signed_in_page(id.site, &event.url);
            hand.taking |= accepted;
            Some(accepted)
        });
        if accepted == Some(true) {
            let _ = self.browser.cover(id, true);
            let engine = SchoolBrowserEngine(self.clone());
            self.tasks.spawn_on(
                &self.runtime,
                async move { engine.take_over_hand(id).await },
            );
        }
        self.publish_hand(id);
    }
}

impl SchoolBrowserEngine {
    /// The identity the sign-in ended with becomes the account's, and the
    /// page the person asked for opens with it.
    async fn take_over_hand(&self, id: BrowserId) {
        let Some(profile) = site_profile(id.site) else {
            return;
        };
        let reads = tokio::time::timeout(READ_WAIT, self.0.browser.apart_cookies(id)).await;
        let accepted = match reads {
            Ok(Ok(reads)) => self.0.sessions.accept_web_sign_in(profile, &reads).await,
            failed => {
                log::warn!(target: "app_core::school_browser", "the sign-in's cookies were not read: {:?}", failed.map(|read| read.err()));
                false
            }
        };
        if !accepted {
            log::info!(target: "app_core::school_browser", "the school does not know the sign-in by hand yet profile={profile:?}");
            self.0.state.with(|state| {
                if let Some(hand) = state.hand_mut(id) {
                    hand.taking = false;
                }
            });
            let _ = self.0.browser.cover(id, false);
            self.0.publish_hand(id);
            return;
        }
        let cancel = tokio_util::sync::CancellationToken::new();
        let written = match self.0.sessions.seed_cold(profile, cancel).await {
            Ok(Some((write, _))) => write.landed().await,
            Ok(None) => Ok(()),
            Err(stop) => Err(stop),
        };
        if let Err(stop) = &written {
            log::warn!(target: "app_core::school_browser", "the identity of the sign-in by hand was not written: {stop:?}");
        } else {
            #[cfg(feature = "volatile-web-sessions")]
            self.0.state.with(|state| state.warm.insert(profile));
        }
        let shown = self.arrive(profile, id).await;
        if self.0.end_hand(id, true).is_none() {
            return;
        }
        log::info!(target: "app_core::school_browser", "signed in by hand profile={profile:?}");
        if let Some(browser) = shown {
            // The page still asks, though the school accepted the person.
            self.0.state.with(|state| {
                if state.awaits_person(browser.site) {
                    if let Some(view) = state.views.get_mut(&browser.site) {
                        view.problem = Some(SchoolWebProblem::StillSignIn);
                    }
                }
            });
        }
        self.0.reopen_stuck(profile, shown);
        if shown.is_some_and(|browser| self.0.state.with(|state| state.enrolling(browser.site))) {
            self.0.resume_otp();
        }
        if let Some(site) = self.0.state.with(|state| state.browsing()) {
            self.0.publish_page(site);
        }
    }
}
