//! Time away: a school page that comes back into the person's sight after
//! `REFRESH_AFTER_AWAY` is opened again, so a session the school ended
//! meanwhile is found on return and recovers there (`Inner::sign_in_page`),
//! not when the person sends a form. What the person sees is the site on
//! screen (`SchoolBrowserEngine::open` and `leave`) while the app is in front
//! (`SchoolBrowserEngine::app_focus`).

use super::*;

/// How long a school page may be out of the person's sight before Core opens
/// it again when it comes back (`SchoolBrowserEngine::refresh_after_away`):
/// long enough that a glance at another tab or app reloads nothing, short
/// enough that a session the school ended meanwhile is found on return and
/// not when the person submits a form.
pub(in crate::browser) const REFRESH_AFTER_AWAY: std::time::Duration =
    std::time::Duration::from_secs(5 * 60);

/// The site that came back after being away long enough to be opened again.
pub(super) fn expired(back: Option<(SchoolSite, std::time::Duration)>) -> Option<SchoolSite> {
    back.filter(|(_, away)| *away >= REFRESH_AFTER_AWAY)
        .map(|(site, _)| site)
}

impl SchoolBrowserEngine {
    /// Time away includes sleep, so use Core's wall clock.
    pub(super) fn now(&self) -> DateTime<Utc> {
        #[cfg(test)]
        if let Some(clock) = self.0.test_clock.get() {
            return *clock.guard();
        }
        app_infra::clock::now()
    }

    #[cfg(test)]
    pub(in crate::browser) fn set_clock(&self, clock: Arc<Mutex<DateTime<Utc>>>) {
        assert!(self.0.test_clock.set(clock).is_ok());
    }

    /// Whether the app is in front, the lifecycle fact every shell already
    /// reports to the planner (`Hint::Foreground` and `Hint::Background`,
    /// which the facade forwards here): the desktop's main window focus,
    /// iOS's scene phase, Android's process start and stop. The site on
    /// screen leaves the person's sight with the app and comes back with
    /// it; after `REFRESH_AFTER_AWAY` its page is opened again. Never
    /// blocks: that runs as a task of the engine.
    pub fn app_focus(&self, active: bool) {
        let back = self
            .0
            .state
            .with(|state| expired(state.views.screen.app_focus(active, self.now())));
        if let Some(site) = back {
            let engine = self.clone();
            self.0.tasks.spawn_on(&self.0.runtime, async move {
                engine.refresh_after_away(site);
            });
        }
    }

    /// `site`'s page came back into the person's sight after
    /// `REFRESH_AFTER_AWAY`: the school may have ended its session
    /// meanwhile, so the page is opened again as the app's Reload opens it
    /// (`reload`: the last school page, with a GET). If the session ended,
    /// that lands on the sign-in page, which recovers by itself
    /// (`Inner::sign_in_page`). Nothing is opened where that would take
    /// something from the person or has nothing to check: a page that is
    /// no longer the one they see, a site without an account, a view with
    /// no page yet or with popups (their pages work through the page under
    /// them), a web operation running for the view, an OTP
    /// enrollment on the portal (they went to their authenticator app), a
    /// failed load (Retry is theirs), the sign-in page itself (its own
    /// recovery and button decide), and a page outside the school sites.
    pub(super) fn refresh_after_away(&self, site: SchoolSite) {
        let due = self.0.state.with(|state| {
            let Some(view) = state.views.get(site) else {
                return false;
            };
            if state.hand(site).is_some() || view.popups() > 0 {
                return false;
            }
            let page = view.main().page();
            let Some(url) = page.url() else {
                return false;
            };
            state.views.screen.seen() == Some(site)
                && site_profile(site).is_some()
                && view.own.op.is_none()
                && !state.enrolling(site)
                && page.failure().is_none()
                && !outside_school(url)
                && Url::parse(url).is_ok_and(|url| !is_sign_in_page(&url))
        });
        if due {
            log::info!(target: "app_school::browser", "reopening after time away site={site:?}");
            let _ = self.reload(site);
        }
    }
}
