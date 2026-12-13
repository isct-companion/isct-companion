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
pub(in crate::school_browser) const REFRESH_AFTER_AWAY: std::time::Duration =
    std::time::Duration::from_secs(5 * 60);

/// Reads the time. Core's wall clock (`crate::clock::now`), not a monotonic
/// one: that stops while the computer sleeps, and a laptop closed overnight
/// was away for the whole night. Tests set their own.
pub(in crate::school_browser) type Clock = Arc<dyn Fn() -> DateTime<Utc> + Send + Sync>;

impl State {
    /// The site whose page the person sees: the one on screen while the app
    /// is in front.
    pub(super) fn seen(&self) -> Option<SchoolSite> {
        self.browsing().filter(|_| !self.app_away)
    }

    /// What the person sees may have changed from `before` at `now`: a page
    /// that left their sight starts its time away, and a page that comes
    /// back after `REFRESH_AFTER_AWAY` or longer is returned. A clock set
    /// back counts as no time away.
    pub(super) fn sight_changed(
        &mut self,
        before: Option<SchoolSite>,
        now: DateTime<Utc>,
    ) -> Option<SchoolSite> {
        let after = self.seen();
        if before == after {
            return None;
        }
        if let Some(left) = before {
            self.unseen.insert(left, now);
        }
        let back = after?;
        let since = self.unseen.remove(&back)?;
        (now - since)
            .to_std()
            .is_ok_and(|away| away >= REFRESH_AFTER_AWAY)
            .then_some(back)
    }
}

impl SchoolBrowserEngine {
    /// Whether the app is in front, the lifecycle fact every shell already
    /// reports to the planner (`Hint::Foreground` and `Hint::Background`,
    /// which the facade forwards here): the desktop's main window focus,
    /// iOS's scene phase, Android's process start and stop. Going to the
    /// background also reads the web's school cookies back into the cookie
    /// manager for the accounts with an open view. The site on
    /// screen leaves the person's sight with the app and comes back with
    /// it; after `REFRESH_AFTER_AWAY` its page is opened again. Never
    /// blocks: that runs as a task of the engine.
    pub(crate) fn app_focus(&self, active: bool) {
        let (back, open) = self.0.state.with(|state| {
            let before = state.seen();
            state.app_away = !active;
            let open: std::collections::HashSet<_> = state
                .views
                .keys()
                .filter_map(|site| site_profile(*site))
                .collect();
            (state.sight_changed(before, (self.0.clock)()), open)
        });
        // Going to the background, the store's school cookies go to the
        // cookie manager: the system may end the process before the app
        // comes back.
        if !active {
            self.0.harvest(
                open.into_iter().collect(),
                crate::school_session::Harvest::Away,
            );
        }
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
    /// them), a web operation or cookie write running for the view, an OTP
    /// enrollment on the portal (they went to their authenticator app), a
    /// failed load (Retry is theirs), the sign-in page itself (its own
    /// recovery and button decide), and a page outside the school sites.
    pub(super) fn refresh_after_away(&self, site: SchoolSite) {
        let due = self.0.state.with(|state| {
            let Some(view) = state.views.get(&site) else {
                return false;
            };
            let enrolling = site == SchoolSite::SciencePortal
                && state.otp.as_ref().is_some_and(otp::Enrollment::active);
            state.seen() == Some(site)
                && site_profile(site).is_some()
                && view.last_page > 0
                && view.popups.is_empty()
                && view.op.is_none()
                && view.write_pending.is_none()
                && !enrolling
                && view.failure.is_none()
                && !crate::school_browser::outside_school(&view.url)
                && Url::parse(&view.url).is_ok_and(|url| !is_sign_in_page(&url))
        });
        if due {
            log::info!(target: "app_core::school_browser", "reopening after time away site={site:?}");
            let _ = self.reload(site);
        }
    }
}
