//! What the person sees of a site, published as `SchoolWebPage`, and the look
//! its pages take.
use super::*;
use app_infra::web_view::send_look;

impl State {
    /// Whose styles the page the person sees of `site` takes: a view passes
    /// through other sites' pages (a portal opens 教務Web), and its own when
    /// the page takes none.
    fn styled_site(&self, site: SchoolSite) -> SchoolSite {
        self.views
            .get(site)
            .and_then(|view| view.front().page().address())
            .and_then(|url| Url::parse(url).ok())
            .and_then(|url| crate::browser::presets::site_of_page(&url))
            .unwrap_or(site)
    }

    /// The page the person sees of `site`, with the revision left for the
    /// caller to stamp; `hold` is the one nobody goes through on the sign-ins
    /// of its account (`Inner::held_firm`).
    fn page(&self, site: SchoolSite, hold: Option<&Hold>) -> SchoolWebPage {
        let mut page = SchoolWebPage {
            site,
            revision: 0,
            url: None,
            popups: 0,
            back: false,
            forward: false,
            notice: None,
            access: None,
            sign_in: false,
            by_hand: false,
            account: site_profile(site),
            otp: (site == SchoolSite::SciencePortal)
                .then(|| self.otp.as_ref().map(|otp| otp.view.clone()))
                .flatten(),
            styles: self
                .customizations
                .get(&self.styled_site(site))
                .and_then(|customization| customization.styles),
        };
        if let Some(hand) = self.hand(site) {
            hand.show(&mut page, self.enrolling(site));
            return page;
        }
        let Some(view) = self.views.get(site) else {
            return page;
        };
        page.access = if view.own.signing_in() {
            Some(SchoolWebAccess::SigningIn)
        } else {
            view.own.problem.map(|problem| problem.panel(hold))
        };
        let front = view.front();
        let shown = front.page();
        page.url = shown.url().map(String::from);
        page.popups = view.popups();
        // Back closes a popup at the start of its history.
        page.back = front.is_popup() || shown.history().back;
        page.forward = shown.history().forward;
        page.notice = shown.failure().cloned();
        page.sign_in = view.own.op.is_none() && front.own.offer;
        if page
            .otp
            .as_ref()
            .is_some_and(|_| self.otp.as_ref().is_some_and(otp::Enrollment::active))
        {
            page.sign_in = false;
            page.access = None;
        }
        page
    }

    /// The page of `site` under the revision it was last stamped with, or a
    /// new revision when it changed since; true when it changed.
    fn stamp_page(&mut self, site: SchoolSite, hold: Option<&Hold>) -> (SchoolWebPage, bool) {
        let mut page = self.page(site, hold);
        if let Some(last) = self.pages.get(&site) {
            page.revision = last.revision;
            if *last == page {
                return (page, false);
            }
        }
        self.page_revision += 1;
        page.revision = self.page_revision;
        self.pages.insert(site, page.clone());
        (page, true)
    }
}

impl SchoolBrowserEngine {
    /// The page the person sees of `site` now. A surface subscribes to
    /// `school-web-page` first and then reads this, keeping the higher
    /// revision.
    pub fn page(&self, site: SchoolSite) -> SchoolWebPage {
        let hold = self.0.held_firm(site);
        self.0
            .state
            .with(|state| state.stamp_page(site, hold.as_ref()).0)
    }

    /// What `site`'s pages take from now on, in every view. A page already
    /// open was styled as before, so a change reloads it (`reload`), wherever
    /// the person made the change; the same customization again leaves it
    /// alone.
    pub fn set_customization(
        &self,
        site: SchoolSite,
        customization: SchoolPageCustomization,
    ) -> Result<(), SchoolBrowserError> {
        if customization.css.len() > 256 * 1024 || customization.javascript.len() > 256 * 1024 {
            return Err(SchoolBrowserError::InvalidInput(
                "School customization exceeds the safe size.".into(),
            ));
        }
        let (changed, showing) = self.0.state.with(|state| {
            let previous = state.customizations.insert(site, customization.clone());
            let showing: Vec<_> = state
                .views
                .iter()
                .filter(|(on, _)| state.styled_site(*on) == site)
                .map(|(on, view)| (on, view.main().page().url().is_some()))
                .collect();
            (
                previous.is_some_and(|previous| previous != customization),
                showing,
            )
        });
        self.0.send_look()?;
        // The page's styles switch follows at once.
        self.0.publish_page(site);
        for (view, loaded) in showing {
            self.0.publish_page(view);
            if changed && loaded {
                self.reload_view(view)?;
            }
        }
        Ok(())
    }

    /// Whose styles switch the page the person sees of `site` shows
    /// (`SchoolWebPage::styles`).
    pub fn styled_site(&self, site: SchoolSite) -> SchoolSite {
        self.0.state.with(|state| state.styled_site(site))
    }
}

impl Inner {
    fn send_look(&self) -> Result<(), BrowserError> {
        let mut sent = self.look.guard();
        let scripts = self
            .state
            .with(|state| crate::browser::presets::document_scripts(&state.customizations));
        send_look(self.browser.as_ref(), &mut sent, scripts)
    }

    pub(super) fn notice(&self, site: SchoolSite, notice: SchoolWebNotice) {
        (self.events)(SchoolWebEvent::Notice { site, notice });
    }

    /// The hold nobody goes through on the sign-ins of `site`'s account,
    /// which its stopped views name.
    fn held_firm(&self, site: SchoolSite) -> Option<Hold> {
        site_profile(site).and_then(|profile| self.sessions.held_firm(profile))
    }

    /// Tells the app the page the person sees of `site` changed. Only the
    /// site on screen is told; `open` and `page` stamp the others.
    pub(super) fn publish_page(&self, site: SchoolSite) {
        self.sync_cover(site);
        // A page that shows only now, or no longer covered, takes its upload.
        if site == SchoolSite::ScienceLms {
            self.offer_submission();
        }
        let hold = self.held_firm(site);
        let page = self.state.with(|state| {
            if state.views.screen.site() != Some(site) {
                return None;
            }
            let (page, changed) = state.stamp_page(site, hold.as_ref());
            changed.then_some(page)
        });
        if let Some(page) = page {
            (self.events)(SchoolWebEvent::Page(page));
        }
    }
}
