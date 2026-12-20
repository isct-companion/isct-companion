//! The app's own controls over the page in front of a site: the address bar,
//! Reload, Back, Forward and Close.
use super::*;

impl SchoolBrowserEngine {
    /// Loads an address the person typed, or a failed page's Retry, in the
    /// frontmost view or popup of the site in front. It changes no surface's
    /// claim on the foreground: for any other site it answers `false` and the
    /// surface opens that site (`open`) as itself.
    pub fn navigate(&self, site: SchoolSite, raw: &str) -> Result<bool, SchoolBrowserError> {
        let url = interactive_url(raw)?;
        if self.0.state.with(|state| state.views.screen.site()) != Some(site) {
            return Ok(false);
        }
        if site == SchoolSite::SciencePortal {
            self.0.leave_otp();
        }
        if self.navigate_by_hand(site, &url)? {
            return Ok(true);
        }
        self.ensure_browser(site, url.clone())?;
        let browser = self.front(site)?;
        self.dispatch(browser, BrowserAction::Navigate(url))?;
        Ok(true)
    }

    /// The app's Reload, the same on every platform: it opens the last
    /// school page of the view or popup in front again with a GET
    /// (`Visit::reopen`), never the engine's reload, so no form is sent
    /// twice. On a known sign-in page of a site with an account it starts a
    /// web operation that signs in first and then opens that same page
    /// (`operation`), and a Reload while one signs the view in joins it. The
    /// page's `sign_in` button calls this too: the way out when the automatic
    /// recovery got stuck.
    pub fn reload(&self, site: SchoolSite) -> Result<bool, SchoolBrowserError> {
        if self.reload_by_hand(site)? {
            return Ok(true);
        }
        self.reload_view(site)
    }

    /// Reload of the resident view or its popup in front.
    pub(super) fn reload_view(&self, site: SchoolSite) -> Result<bool, SchoolBrowserError> {
        if site == SchoolSite::SciencePortal {
            self.0.leave_otp();
        }
        let Ok(browser) = self.front(site) else {
            return Ok(false);
        };
        let (joins, on_sign_in, reopen) = self.0.state.with(|state| {
            let on_sign_in = state
                .url_of(browser)
                .is_some_and(|url| is_sign_in_page(&url));
            // An operation signing the view in, or one whose page is the
            // sign-in page, takes the Reload in; one only loading its target
            // gives way to it.
            let joins = state.op(site).is_some_and(|op| op.covering || on_sign_in);
            let reopen = state
                .visit(browser)
                .cloned()
                .unwrap_or_default()
                .reopen(site);
            (joins, on_sign_in, reopen)
        });
        if joins {
            return Ok(true);
        }
        if let Some(profile) =
            site_profile(site).filter(|_| on_sign_in && self.0.sessions.seeds_web())
        {
            self.0.start(site, browser, profile, Start::Reload);
            return Ok(true);
        }
        let Some(url) = reopen else {
            return Ok(false);
        };
        self.dispatch(browser, BrowserAction::Navigate(url))?;
        Ok(true)
    }

    /// The app's Back, through the engine's own history. A popup at the
    /// start of its history closes instead, as a browser closes a tab a page
    /// opened, and the page under it is in front again.
    pub fn back(&self, site: SchoolSite) -> Result<bool, SchoolBrowserError> {
        if let Some(stepped) = self.step_by_hand(site, true)? {
            return Ok(stepped);
        }
        if site == SchoolSite::SciencePortal {
            self.0.leave_otp();
        }
        let Some((browser, popup, history)) = self.front_history(site) else {
            return Ok(false);
        };
        if history.back {
            self.dispatch(browser, BrowserAction::GoBack)?;
            return Ok(true);
        }
        if popup {
            self.0.popup_closed(browser, true);
        }
        Ok(popup)
    }

    /// The app's Forward, the counterpart of Back.
    pub fn forward(&self, site: SchoolSite) -> Result<bool, SchoolBrowserError> {
        if let Some(stepped) = self.step_by_hand(site, false)? {
            return Ok(stepped);
        }
        if site == SchoolSite::SciencePortal {
            self.0.leave_otp();
        }
        let Some((browser, _, history)) = self.front_history(site) else {
            return Ok(false);
        };
        if !history.forward {
            return Ok(false);
        }
        self.dispatch(browser, BrowserAction::GoForward)?;
        Ok(true)
    }

    /// The view or popup in front of `site`, whether it is a popup, and its
    /// history.
    fn front_history(&self, site: SchoolSite) -> Option<(BrowserId, bool, History)> {
        self.0.state.with(|state| {
            let front = state.views.get(site)?.front();
            Some((front.id(), front.is_popup(), front.page().history()))
        })
    }

    /// Closes the frontmost popup over `site`'s view, and any it opened, or
    /// leaves the sign-in by hand in its place.
    pub fn close_popup(&self, site: SchoolSite) -> Result<bool, SchoolBrowserError> {
        if self.close_by_hand(site) {
            return Ok(true);
        }
        let popup = self.0.state.with(|state| {
            let front = state.views.get(site)?.front();
            front.is_popup().then(|| front.id())
        });
        let Some(popup) = popup else {
            return Ok(false);
        };
        self.0.popup_closed(popup, true);
        Ok(true)
    }

    fn front(&self, site: SchoolSite) -> Result<BrowserId, SchoolBrowserError> {
        self.0
            .state
            .guard()
            .front(site)
            .ok_or_else(|| SchoolBrowserError::InvalidInput("School view is not open.".into()))
    }
}

pub(super) fn interactive_url(raw: &str) -> Result<Url, SchoolBrowserError> {
    let safe = browsing_url(raw).ok_or_else(|| {
        SchoolBrowserError::InvalidInput(
            "Enter an HTTP or HTTPS URL without embedded credentials.".into(),
        )
    })?;
    Url::parse(&safe).map_err(|_| SchoolBrowserError::InvalidInput("Web URL is invalid.".into()))
}
