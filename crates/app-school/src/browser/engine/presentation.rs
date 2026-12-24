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
        SchoolWebEntry::OtpSetup { .. } => {
            Some(app_rules::school::addresses::EXTIC_OTP_SETTINGS.into())
        }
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
        let already_open = view.is_some();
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
        let unsigned = entry == SchoolWebEntry::Unsigned;
        let unsigned = unsigned || enrollment.is_some();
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
        let url = interactive_url(&target)?;
        // A view the App sends somewhere: a new one, or one an entry gives
        // a target, whatever page it shows now. Revealing a view as it is
        // navigates nothing, and keeps its exact native URL.
        let navigates = view.is_none() || explicit_target;
        // Where the account's identity can be written, a web operation opens
        // the target (`operation`); an unsigned entry never does.
        let operation =
            site_profile(site).filter(|_| navigates && !unsigned && self.0.sessions.seeds_web());
        // A new view that gets the account's identity starts blank: its
        // store exists before the cookies are written, and its first page
        // loads after.
        let starts_blank = operation.is_some();
        let starts_blank = starts_blank || enrollment.is_some();
        let created = match view {
            Some(browser) => Ok(browser),
            None if starts_blank => Url::parse("about:blank")
                .map_err(|_| SchoolBrowserError::InvalidInput("Web URL is invalid.".into()))
                .and_then(|initial| self.ensure_browser(site, initial)),
            None => self.ensure_browser(site, url.clone()),
        };
        if site == SchoolSite::ScienceLms {
            self.0.state.with(|state| {
                if let Some(pending) = state.submission.as_mut() {
                    pending.opened |= pending.matches(url.as_str());
                }
            });
        }
        let opened = (|| {
            let browser = created?;
            // A page the entry opens anyway needs no reopening after time away.
            let back = self.present(site, surface)?;
            if unsigned {
                self.0.state.with(|state| {
                    if let Some(visit) = state.visit_mut(browser) {
                        visit.leave();
                        if enrollment.is_none() {
                            visit.ask(&url);
                        }
                    }
                });
            } else if navigates {
                // Where a sign-in on the way comes back to, whoever opens it.
                self.0.state.with(|state| {
                    if let Some(visit) = state.visit_mut(browser) {
                        visit.ask(&url);
                    }
                });
            }
            // An app link lands in the view itself, never under a popup.
            if already_open && explicit_target {
                self.0.close_popups(site);
            }
            if let Some(username) = enrollment.as_ref() {
                if self.start_otp(browser, username)? {
                    self.dispatch(browser, BrowserAction::Navigate(url.clone()))?;
                }
                return Ok(());
            }
            match operation {
                Some(profile) => self.0.start(site, browser, profile, Start::Go(url.clone())),
                None if already_open && navigates => {
                    self.dispatch(browser, BrowserAction::Navigate(url.clone()))?;
                }
                // A view coming back on the sign-in page it reached while
                // hidden.
                None => {
                    let front = self.0.state.with(|state| {
                        let front = state.front(site)?;
                        is_sign_in_page(&state.url_of(front)?).then_some(front)
                    });
                    if let Some(front) = front {
                        self.0.sign_in_page(front);
                    } else if back.is_some() {
                        self.refresh_after_away(site);
                    }
                }
            }
            Ok::<_, SchoolBrowserError>(())
        })();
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

    // Every way to a school page creates its view here first.
    #[cfg(feature = "demo")]
    pub(super) fn ensure_browser(
        &self,
        _site: SchoolSite,
        _initial: Url,
    ) -> Result<BrowserId, SchoolBrowserError> {
        Err(SchoolBrowserError::Platform(
            "The demo has no school web.".into(),
        ))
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
        self.change_front(
            Some(SchoolWebSurface {
                site,
                id: surface.into(),
            }),
            None,
        )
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
