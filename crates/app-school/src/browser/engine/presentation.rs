//! Bringing a site's view on screen for a surface, and taking it off.
use super::*;
use crate::browser::SchoolWebSurface;

/// The target `entry` sends `site`'s view to when `surface` opens it, and
/// `presenter` showed it last; `None` keeps the page as it is
/// (`approach/school-web-front-page`). Only the entry and the presenter
/// decide, never the address the view shows: Resume and a Return to the
/// surface that presented it keep the page, while Go, a Return from another
/// surface (taken as a Go) and an unsigned entry always navigate, so an
/// explicit Go to the page already shown still opens it and may start the
/// identity's recovery.
pub(super) fn entry_target(
    entry: SchoolWebEntry,
    presenter: Option<&str>,
    surface: &str,
    site: SchoolSite,
) -> Option<String> {
    match entry {
        SchoolWebEntry::Resume => None,
        SchoolWebEntry::Return { .. } if presenter == Some(surface) => None,
        SchoolWebEntry::Go { url } | SchoolWebEntry::Return { url } => Some(url),
        SchoolWebEntry::Unsigned => Some(site.start_url().to_string()),
        SchoolWebEntry::OtpSetup { .. } => Some(otp::ENTRY.into()),
    }
}

/// What an entry asks of a site's view, once it is read.
struct Opening {
    site: SchoolSite,
    url: Url,
    /// The view that is open already.
    view: Option<BrowserId>,
    /// The entry names a target, not the page the view shows.
    explicit_target: bool,
    /// The person wants the page without the app's sign-in.
    unsigned: bool,
    /// The account name of an App OTP setup.
    enrollment: Option<String>,
}

impl Opening {
    /// Whether the App sends the view somewhere: a new one, or one an entry
    /// gives a target, whatever page it shows now. Revealing a view as it is
    /// navigates nothing, and keeps its exact native URL.
    fn navigates(&self) -> bool {
        self.view.is_none() || self.explicit_target
    }
}

impl SchoolBrowserEngine {
    /// Brings `site`'s view on screen for `surface`, an opaque id of the app
    /// page showing it, which becomes the site's presenter.
    pub fn open(
        &self,
        site: SchoolSite,
        surface: &str,
        entry: SchoolWebEntry,
    ) -> Result<SchoolWebResult, SchoolBrowserError> {
        let _entered = self.0.runtime.enter();
        let (view, current, presenter) = {
            let state = self.0.state.guard();
            let view = state.views.get(site);
            (
                view.map(|view| view.main().id()),
                view.and_then(|view| view.main().page().url().map(String::from)),
                view.and_then(|view| view.presenter().map(String::from)),
            )
        };
        let enrollment = match &entry {
            SchoolWebEntry::OtpSetup { username } if site == SchoolSite::SciencePortal => {
                Some(username.clone())
            }
            SchoolWebEntry::OtpSetup { .. } => {
                return Err(SchoolBrowserError::InvalidInput(
                    "OTP setup requires the Science Tokyo portal.".into(),
                ))
            }
            _ => None,
        };
        let unsigned = entry == SchoolWebEntry::Unsigned || enrollment.is_some();
        let target = entry_target(entry.clone(), presenter.as_deref(), surface, site);

        if enrollment.is_none() && site == SchoolSite::SciencePortal && target.is_some() {
            self.0.leave_otp();
        }
        if enrollment.is_some() {
            // The setup starts over, with its own sign-in.
            self.close_by_hand(site);
        } else if let Some(opened) = self.open_by_hand(site, surface, &entry)? {
            return Ok(opened);
        }
        if unsigned {
            self.stop_sign_in(site, false);
        }

        let explicit_target = target.is_some();
        let target = target
            .or(current)
            .or_else(|| self.restored_target(site))
            .unwrap_or_else(|| site.start_url().to_string());
        let opening = Opening {
            site,
            url: interactive_url(&target)?,
            view,
            explicit_target,
            unsigned,
            enrollment,
        };
        let created = self.view_for(&opening);
        if site == SchoolSite::ScienceLms {
            self.0.state.with(|state| {
                if let Some(pending) = state.submission.as_mut() {
                    pending.opened |= pending.matches(opening.url.as_str());
                }
            });
        }
        let opened = created.and_then(|browser| self.show(&opening, browser, surface));
        if let Err(error) = opened {
            let _ = self.leave(surface);
            return Err(error);
        }
        self.0.publish_page(site);
        Ok(SchoolWebResult {
            site,
            url: self.page(site).url.unwrap_or(target),
            phase: "navigationDispatched",
        })
    }

    /// The account whose identity a web operation writes before it opens the
    /// target (`operation`), where one can be written; an unsigned entry never
    /// has one.
    fn operating_profile(&self, opening: &Opening) -> Option<SchoolAuthProfile> {
        site_profile(opening.site)
            .filter(|_| opening.navigates() && !opening.unsigned && self.0.sessions.seeds_web())
    }

    /// The site's view, made when there is none. A new view that gets the
    /// account's identity starts blank: its store exists before the cookies
    /// are written, and its first page loads after.
    fn view_for(&self, opening: &Opening) -> Result<BrowserId, SchoolBrowserError> {
        if let Some(browser) = opening.view {
            return Ok(browser);
        }
        let starts_blank =
            self.operating_profile(opening).is_some() || opening.enrollment.is_some();
        let initial = if starts_blank {
            Url::parse("about:blank")
                .map_err(|_| SchoolBrowserError::InvalidInput("Web URL is invalid.".into()))?
        } else {
            opening.url.clone()
        };
        self.ensure_browser(opening.site, initial)
    }

    /// Puts the view `browser` on screen for `surface` and sends it where the
    /// entry asks.
    fn show(
        &self,
        opening: &Opening,
        browser: BrowserId,
        surface: &str,
    ) -> Result<(), SchoolBrowserError> {
        let site = opening.site;
        // A page the entry opens anyway needs no reopening after time away.
        let back = self.present(site, surface)?;
        self.0.state.with(|state| {
            let Some(visit) = state.visit_mut(browser) else {
                return;
            };
            if opening.unsigned {
                visit.leave();
            }
            // Where a sign-in on the way comes back to, whoever opens it.
            if opening.enrollment.is_none() && (opening.unsigned || opening.navigates()) {
                visit.ask(&opening.url);
            }
        });
        let already_open = opening.view.is_some();
        // An app link lands in the view itself, never under a popup.
        if already_open && opening.explicit_target {
            self.0.close_popups(site);
        }

        if let Some(username) = &opening.enrollment {
            if self.start_otp(browser, username)? {
                self.dispatch(browser, BrowserAction::Navigate(opening.url.clone()))?;
            }
            return Ok(());
        }
        if let Some(profile) = self.operating_profile(opening) {
            let start = Start::Go(opening.url.clone());
            self.0.start(site, browser, profile, start);
        } else if already_open && opening.navigates() {
            self.dispatch(browser, BrowserAction::Navigate(opening.url.clone()))?;
        } else {
            self.look_again(site, back.is_some());
        }
        Ok(())
    }

    /// A view shown as it was: a sign-in page it reached while hidden is
    /// recovered now, and a page `away` long enough is opened again.
    fn look_again(&self, site: SchoolSite, away: bool) {
        let front = self.0.state.with(|state| {
            let front = state.front(site)?;
            is_sign_in_page(&state.url_of(front)?).then_some(front)
        });
        if let Some(front) = front {
            self.0.sign_in_page(front);
        } else if away {
            self.refresh_after_away(site);
        }
    }

    // Every way to a school page creates its view here first.
    #[cfg(feature = "demo")]
    pub(super) fn ensure_browser(
        &self,
        _site: SchoolSite,
        _initial: Url,
    ) -> Result<BrowserId, SchoolBrowserError> {
        Err(SchoolBrowserError::Platform("The demo has no school web.".into()))
    }

    #[cfg(not(feature = "demo"))]
    pub(super) fn ensure_browser(
        &self,
        site: SchoolSite,
        initial: Url,
    ) -> Result<BrowserId, SchoolBrowserError> {
        let created = {
            let mut state = self.0.state.guard();
            if self.0.sessions.web_cleanup_pending() {
                return Err(SchoolBrowserError::SignOutIncomplete);
            }
            if let Some(view) = state.views.get(site) {
                return Ok(view.main().id());
            }
            state.views.open(site, initial.to_string())
        };
        if let Err(error) = self.0.browser.ensure(created, initial) {
            self.0.state.guard().views.close(created);
            return Err(error.into());
        }
        Ok(created)
    }

    /// Puts `surface` in front with `site`'s view. Returns the site when its
    /// page came back into the person's sight after `REFRESH_AFTER_AWAY`; the
    /// caller decides whether a page it opens anyway makes that moot.
    pub(super) fn present(
        &self,
        site: SchoolSite,
        surface: &str,
    ) -> Result<Option<SchoolSite>, SchoolBrowserError> {
        self.change_front(Some(SchoolWebSurface { site, id: surface.into() }), None)
    }

    /// A surface can release only its own presentation.
    pub fn leave(&self, surface: &str) -> Result<(), SchoolBrowserError> {
        self.change_front(None, Some(surface)).map(drop)
    }

    /// A native route has taken the entire window.
    pub fn leave_screen(&self) -> Result<(), SchoolBrowserError> {
        self.change_front(None, None).map(drop)
    }

    fn change_front(
        &self,
        front: Option<SchoolWebSurface>,
        releasing: Option<&str>,
    ) -> Result<Option<SchoolSite>, SchoolBrowserError> {
        let _entered = self.0.runtime.enter();
        let site = front.as_ref().map(|front| front.site);
        let (previous, back) = {
            let mut state = self.0.state.guard();
            if releasing.is_some()
                && releasing != state.views.screen.front().map(|front| front.id.as_str())
            {
                return Ok(None);
            }
            if !state.views.claim(front.as_ref()) {
                return Ok(None);
            }
            let previous = state.views.screen.site();
            // All hosts enqueue this port on their UI transport. Ordering the
            // command with the ownership change also orders a late leave.
            self.0.browser.present(front.clone())?;
            let back = state.views.screen.bring_to_front(front, self.now());
            let back = away::expired(back);
            if previous == site {
                return Ok(back);
            }
            if site != Some(SchoolSite::SciencePortal) {
                if let Some(otp) = state.otp.as_mut() {
                    otp.stop();
                }
            }
            (previous, back)
        };
        if previous == Some(SchoolSite::Kyomu) {
            let hook = self.0.kyomu_left.guard().clone();
            if let Some(hook) = hook {
                hook();
            }
        }
        if previous == Some(SchoolSite::ScienceLms) {
            self.0.submission_page_left();
        }
        if let Some(site) = site {
            self.0.publish_page(site);
        }
        Ok(back)
    }
}
