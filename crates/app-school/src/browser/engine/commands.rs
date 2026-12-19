//! Commands sent to the views, and what a navigation leaves behind as it goes.
use super::*;

impl SchoolBrowserEngine {
    pub(super) fn dispatch(
        &self,
        browser: BrowserId,
        command: BrowserAction,
    ) -> Result<ActionId, SchoolBrowserError> {
        self.0.dispatch(browser, command)
    }
}

impl Inner {
    pub(super) fn dispatch(
        &self,
        browser: BrowserId,
        command: BrowserAction,
    ) -> Result<ActionId, SchoolBrowserError> {
        self.dispatch_for(browser, command, None)
    }

    /// Sends `command` to `browser`. A navigation that is not operation
    /// `op`'s own supersedes the view's operation.
    pub(super) fn dispatch_for(
        &self,
        browser: BrowserId,
        command: BrowserAction,
        op: Option<u64>,
    ) -> Result<ActionId, SchoolBrowserError> {
        let action = ActionId(self.next_action.fetch_add(1, Ordering::Relaxed));
        if self.state.with(|state| state.is_hand(browser)) {
            self.browser.dispatch(BrowserCommand {
                browser,
                action,
                command,
            })?;
            return Ok(action);
        }
        let navigation = matches!(
            command,
            BrowserAction::Navigate(_) | BrowserAction::GoBack | BrowserAction::GoForward
        );
        let mut superseded = None;
        // A navigation Core sends leaves the failure it may fix behind.
        let cleared = navigation
            && self.state.with(|state| {
                if let Some(view) = state.views.get_mut(browser.site).filter(|_| op.is_none()) {
                    superseded = view.own.op.take();
                    view.own.problem = None;
                }
                if let Some(visit) = state.visit_mut(browser) {
                    visit.sent();
                }
                state.views.sent(browser, action)
            });
        if let Some(superseded) = &superseded {
            superseded.cancel();
            self.sync_cover(browser.site);
        }
        if cleared || superseded.is_some() {
            self.publish_page(browser.site);
        }
        self.sent(
            browser,
            self.browser.dispatch(BrowserCommand {
                browser,
                action,
                command,
            }),
        )?;
        Ok(action)
    }

    pub(super) fn dispatch_eval(
        &self,
        browser: BrowserId,
        script: String,
    ) -> Result<(), SchoolBrowserError> {
        let action = ActionId(self.next_action.fetch_add(1, Ordering::Relaxed));
        self.sent(
            browser,
            self.browser.dispatch(BrowserCommand {
                browser,
                action,
                command: BrowserAction::Eval(script),
            }),
        )?;
        Ok(())
    }

    fn sent(
        &self,
        browser: BrowserId,
        result: Result<(), BrowserError>,
    ) -> Result<(), BrowserError> {
        if let Err(BrowserError::Unavailable(_)) = &result {
            self.closed(browser);
        }
        result
    }
}
