use super::*;
use crate::school_browser::SchoolWebSurface;

impl State {
    pub(super) fn browsing(&self) -> Option<SchoolSite> {
        self.foreground.as_ref().map(|front| front.site)
    }
}

impl SchoolBrowserEngine {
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
                && releasing != state.foreground.as_ref().map(|front| front.id.as_str())
            {
                return Ok(None);
            }
            if let Some(front) = &front {
                if let Some(view) = state.views.get_mut(&front.site) {
                    view.presenter = Some(front.id.clone());
                }
            }
            if state.foreground == front {
                return Ok(None);
            }
            let previous = state.browsing();
            let before = state.seen();
            // All hosts enqueue this port on their UI transport. Ordering the
            // command with the ownership change also orders a late leave.
            self.0.browser.present(front.clone())?;
            state.foreground = front;
            let back = state.sight_changed(before, (self.0.clock)());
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
        match site {
            Some(site) => self.0.publish_page(site),
            None => self.0.tell_by_hand(),
        }
        Ok(back)
    }
}
