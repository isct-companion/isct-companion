//! What the host reports: pages, failures, history, downloads and closed
//! windows.
use super::*;
use crate::browser::policy::restore_record;
use visit::Arrival;

/// Takes the host's reports for as long as the engine lives.
pub(super) struct Listener(pub(super) Weak<Inner>);

impl BrowserListener<SchoolSite> for Listener {
    fn can_present_ui(&self, browser: BrowserId) -> bool {
        self.0.upgrade().is_some_and(|inner| {
            !inner.tasks.is_closed()
                && inner.state.with(|state| {
                    if state.is_hand(browser) {
                        return state.hand_shown(browser);
                    }
                    state.views.takes_input(browser)
                })
        })
    }

    fn page_loaded(&self, event: PageLoaded) {
        if let Some(inner) = self.0.upgrade() {
            let owner = inner.clone();
            let _entered = inner.runtime.enter();
            inner.tasks.spawn(async move {
                owner.page_loaded(event);
            });
        }
    }
    fn script_allowed(&self, page: PageId, action: ActionId, url: &Url) -> bool {
        self.0.upgrade().is_some_and(|inner| {
            if inner.probing(page, action) {
                inner.probe_allowed(page, action, url)
            } else {
                inner.otp_script_allowed(page, action, url)
            }
        })
    }
    fn script_result(&self, page: PageId, action: ActionId, result: Option<String>) {
        if let Some(inner) = self.0.upgrade() {
            if inner.probing(page, action) {
                inner.probe_result(page, action, result);
            } else {
                inner.otp_result(page, action, result);
            }
        }
    }
    fn load_failed(&self, event: LoadFailed) {
        if let Some(inner) = self.0.upgrade() {
            inner.load_failed(event);
        }
    }
    fn history_changed(&self, browser: BrowserId, history: History) {
        if let Some(inner) = self.0.upgrade() {
            inner.history_changed(browser, history);
        }
    }
    fn decide_navigation(&self, request: NavigationRequest) -> NavigationDecision {
        self.0
            .upgrade()
            .map_or(NavigationDecision::Deny(DenyReason::Closed), |inner| {
                inner.decide_navigation(request)
            })
    }
    fn new_window(&self, request: NewWindowRequest) -> NewWindowDecision {
        self.0
            .upgrade()
            .map_or(NewWindowDecision::Deny(DenyReason::Closed), |inner| inner.new_window(request))
    }
    fn became_download(&self, event: BecameDownload) {
        if let Some(inner) = self.0.upgrade() {
            inner.became_download(event);
        }
    }
    fn closed(&self, browser: BrowserId) {
        if let Some(inner) = self.0.upgrade() {
            if inner.state.with(|state| state.is_hand(browser)) {
                SchoolBrowserEngine(inner).cancel_hand(browser, false);
                return;
            }
            inner.closed(browser);
        }
    }
}

/// What a view's new page found the engine in, read as it arrived.
struct Moved {
    arrival: Arrival,
    /// Its site is on screen.
    foreground: bool,
    guide: Option<String>,
    /// Where the restore record goes, and the epoch it is written in.
    restore: Option<(std::path::PathBuf, u64)>,
}

impl Inner {
    fn page_loaded(self: &Arc<Self>, event: PageLoaded) {
        if self.state.with(|state| state.is_hand(event.page.browser)) {
            self.hand_loaded(event);
            return;
        }
        if self.tasks.is_closed() {
            return;
        }
        self.submission_page_replaced(event.page);
        if self
            .state
            .with(|state| state.views.is_view(event.page.browser))
        {
            self.page_available(event);
        } else {
            self.popup_loaded(event);
        }
    }

    /// A popup's page moves the address the person sees (its look came with
    /// the document, `send_look`); Core runs nothing else in it, keeps no
    /// restore record, and only recovers its sign-in page.
    fn popup_loaded(self: &Arc<Self>, event: PageLoaded) {
        let browser = event.page.browser;
        let Some(url) = browsing_url(event.url.as_str()) else {
            return;
        };
        let arrival = self.state.with(|state| {
            if !state.views.arrived(event.page, event.cause, url) {
                return None;
            }
            Some(state.visit_mut(browser)?.arrive(browser.site, &event.url))
        });
        let Some(arrival) = arrival else {
            return;
        };

        self.page_moves.moved();
        let (signed_in, left) = match arrival {
            Arrival::Elsewhere { own } => {
                self.publish_page(browser.site);
                self.return_to(browser, own);
                return;
            }
            Arrival::Here { signed_in, left_hand_in } => (signed_in, left_hand_in),
        };
        self.left_hand_in(left);
        if signed_in {
            self.signed_in(browser);
        }
        self.publish_page(browser.site);
        self.arrived(browser, &event.url);
        self.page_landed(&event);
    }

    /// The operation waiting for the page of `event` hears where it is, and a
    /// sign-in page is recovered or left to the person.
    fn page_landed(self: &Arc<Self>, event: &PageLoaded) {
        let browser = event.page.browser;
        let Some(landing) = Landing::of(browser.site, &event.url) else {
            return;
        };
        self.landed(browser, event.cause, landing);
        if matches!(landing, Landing::SignIn | Landing::SignedOut) {
            self.sign_in_page(browser);
        }
    }

    fn page_available(self: &Arc<Self>, event: PageLoaded) {
        let browser = event.page.browser;
        let site = browser.site;
        let official_loaded = restore_record(event.url.as_str());
        let Some(safe_loaded) = browsing_url(event.url.as_str()) else {
            return;
        };
        let moved = self.state.with(|state| {
            if !state
                .views
                .arrived(event.page, event.cause, safe_loaded.clone())
            {
                return None;
            }
            let foreground = state.views.screen.site() == Some(site);
            let arrival = state.visit_mut(browser)?.arrive(site, &event.url);
            // Another page: what an operation left to say is over.
            if matches!(arrival, Arrival::Here { .. }) {
                let signing = &mut state.views.get_mut(site)?.own;
                if signing.op.is_none() {
                    signing.problem = None;
                }
            }
            let guide = (SchoolSite::for_url(&safe_loaded) == Some(SchoolSite::Kyomu))
                .then(|| crate::browser::kyomu_guide::script(&state.guide))
                .flatten();
            let restore = foreground.then(|| state.restore.clone()).flatten();
            Some(Moved {
                arrival,
                foreground,
                guide,
                restore,
            })
        });
        let Some(Moved {
            arrival,
            foreground,
            guide,
            restore,
        }) = moved
        else {
            return;
        };

        let (signed_in, left) = match arrival {
            // That page is the landing.
            Arrival::Elsewhere { own } => {
                self.page_moves.moved();
                if foreground {
                    self.publish_page(site);
                }
                self.return_to(browser, own);
                return;
            }
            Arrival::Here { signed_in, left_hand_in } => (signed_in, left_hand_in),
        };
        self.left_hand_in(left);
        self.page_moves.moved();
        if signed_in {
            self.signed_in(browser);
        }
        self.arrived(browser, &event.url);
        // Under a sign-in by hand it is the page that sign-in ends on.
        if self
            .state
            .with(|state| state.enrolling(site) && state.hand(site).is_none())
        {
            self.otp_page(&event);
            return;
        }
        // The opener behind a popup does not move the page on screen.
        if foreground {
            self.publish_page(site);
        }
        // A sign-in page is nowhere to come back to.
        let restore = restore.filter(|_| !is_sign_in_page(&event.url));
        if let (Some((path, epoch)), Some(official)) = (restore, official_loaded.as_ref()) {
            self.write_restore(path, epoch, site, official.clone());
        }
        self.page_landed(&event);
        // External browsing gets history/address updates, never school
        // scripts, customizations or a pending submission.
        if official_loaded.is_none() {
            return;
        }
        self.offer_submission();
        if let Some(guide) = guide {
            let _ = self.dispatch_eval(browser, guide);
        }
    }

    fn load_failed(&self, event: LoadFailed) {
        // A load the engine gave up for another one, or one the rule table
        // cancelled, is not a failure of the page.
        if event.reason == LoadFailure::Cancelled {
            return;
        }
        let browser = event.page.browser;
        log::info!(
            target: "app_school::browser",
            "load failed site={:?} reason={:?} host={} path={}: {}",
            browser.site,
            event.reason,
            event.url.as_ref().and_then(Url::host_str).unwrap_or("-"),
            event.url.as_ref().map_or("-", bare_path),
            event.message
        );
        let failure = SchoolWebFailure {
            url: event
                .url
                .as_ref()
                .and_then(|url| browsing_url(url.as_str())),
            reason: event.reason,
        };
        if self.state.with(|state| state.is_hand(browser)) {
            self.hand_failed(event.page, failure);
            return;
        }
        let failed = self.state.with(|state| {
            let failed = state.views.failed(event.page, event.cause, failure);
            if failed && browser.site == SchoolSite::SciencePortal && state.views.is_view(browser) {
                if let Some(otp) = state.otp.as_mut() {
                    otp.stop();
                }
            }
            failed
        });
        if failed {
            self.submission_page_replaced(event.page);
        }
        self.page_moves.moved();
        self.publish_page(browser.site);
        self.landed(browser, event.cause, Landing::Failed);
    }

    fn history_changed(&self, browser: BrowserId, history: History) {
        if self.state.with(|state| state.is_hand(browser)) {
            self.hand_history(browser, history);
            return;
        }
        if self
            .state
            .with(|state| state.views.history_changed(browser, history))
        {
            self.publish_page(browser.site);
        }
    }

    /// A popup opened only for a file that is saved has nothing left to
    /// show, so it closes, as a browser closes an empty download tab. A file
    /// shown in place, or a popup that already had a page, stays.
    fn became_download(&self, event: BecameDownload) {
        let popup = event.page.browser;
        let is_popup = self.state.with(|state| {
            if let Some(visit) = state.visit_mut(popup) {
                visit.stayed();
            }
            let window = state.views.window(popup);
            window.is_some_and(|window| window.is_popup())
        });
        if is_popup && !event.had_page && event.disposition == DownloadDisposition::Saved {
            log::info!(target: "app_school::browser", "closing a popup that became a download site={:?}", popup.site);
            self.popup_closed(popup, true);
        }
    }

    /// Forgets a popup and the ones it opened. `dispose` also asks the host to
    /// close it; a host that reported the close itself has done so.
    pub(super) fn popup_closed(&self, popup: BrowserId, dispose: bool) {
        let removed = self.state.with(|state| {
            let removed = state.views.close_popup(popup);
            // An operation on a popup that closed ends with it.
            if let Some(op) = state
                .op(popup.site)
                .filter(|op| removed.contains(&op.browser))
            {
                op.cancel();
            }
            removed
        });
        if removed.is_empty() {
            return;
        }
        for id in &removed {
            if dispose || *id != popup {
                let _ = self.browser.dispose(*id);
            }
        }
        self.publish_page(popup.site);
    }

    /// Closes every popup over `site`'s view.
    pub(super) fn close_popups(&self, site: SchoolSite) {
        let opened = self.state.with(|state| {
            let view = state.views.get(site).map(|view| view.main().id());
            view.map_or_else(Vec::new, |view| state.views.opened_by(view))
        });
        for popup in opened {
            self.popup_closed(popup, true);
        }
    }

    /// Forgets a view generation the shell closed or could not create, so the
    /// next request creates a new view instead of dispatching into nothing.
    pub(super) fn closed(&self, browser: BrowserId) {
        let view = self.state.with(|state| {
            let view = state.views.close(browser)?;
            if browser.site == SchoolSite::ScienceLms {
                state.leave_submission();
            }
            if browser.site == SchoolSite::SciencePortal {
                if let Some(otp) = state.otp.as_mut() {
                    otp.stop();
                }
            }
            Some(view)
        });
        let Some(view) = view else {
            self.popup_closed(browser, false);
            return;
        };
        if let Some(op) = &view.own.op {
            op.cancel();
        }
        // The host closes a view's popups with it.
        self.publish_page(browser.site);
    }
}
