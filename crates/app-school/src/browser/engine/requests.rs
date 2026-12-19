//! What a page asks for before it happens, a navigation or a window, and the
//! rule table's answer applied to the view that asks.
use super::*;
use crate::browser::policy::google_account_page;
use app_infra::web_view::{navigation_rule, new_window_rule, Verdict};

impl Inner {
    fn alive(&self, browser: BrowserId) -> bool {
        !self.tasks.is_closed() && self.state.with(|state| state.alive(browser))
    }

    pub(super) fn decide_navigation(&self, request: NavigationRequest) -> NavigationDecision {
        let browser = request.page.browser;
        if !self.alive(browser) {
            denied(browser.site, DenyReason::Closed, &request.url);
            return NavigationDecision::Deny(DenyReason::Closed);
        }
        match navigation_rule(&request, google_account_page) {
            Verdict::External if !self.state.guard().in_front(browser) => {
                denied(browser.site, DenyReason::Background, &request.url);
                NavigationDecision::Deny(DenyReason::Background)
            }
            Verdict::Allow | Verdict::Popup => {
                self.state.with(|state| {
                    if request.main_frame && browser.site == SchoolSite::SciencePortal {
                        let view = state.views.get_mut(browser.site);
                        if let Some(view) = view.filter(|view| view.main().id() == browser) {
                            view.own.otp_loading = true;
                        }
                    }
                    if let Some(visit) = state.visit_mut(browser) {
                        visit.requested(&request);
                    }
                });
                NavigationDecision::Allow
            }
            Verdict::External => {
                log::info!(target: "app_school::browser", "to system browser site={:?} host={} path={}", browser.site, request.url.host_str().unwrap_or("-"), bare_path(&request.url));
                NavigationDecision::External(request.url)
            }
            Verdict::Deny(reason) => {
                denied(browser.site, reason, &request.url);
                if reason == DenyReason::Cleartext && request.main_frame {
                    self.refused(
                        request.page,
                        SchoolWebFailure {
                            url: browsing_url(request.url.as_str()),
                            reason: LoadFailure::Cleartext,
                        },
                    );
                }
                NavigationDecision::Deny(reason)
            }
            Verdict::SkipEntry => {
                denied(browser.site, DenyReason::Resubmission, &request.url);
                NavigationDecision::SkipEntry
            }
            Verdict::ReloadAsGet => {
                denied(browser.site, DenyReason::Resubmission, &request.url);
                let mut url = request.url.clone();
                url.set_fragment(None);
                let shown = self.state.guard().shown(browser);
                if self
                    .dispatch(browser, BrowserAction::Navigate(url.clone()))
                    .is_ok()
                    && shown
                {
                    if let Some(url) = browsing_url(url.as_str()) {
                        self.notice(browser.site, SchoolWebNotice::Reopened { url });
                    }
                }
                NavigationDecision::Deny(DenyReason::Resubmission)
            }
        }
    }

    pub(super) fn new_window(&self, request: NewWindowRequest) -> NewWindowDecision {
        let opener = request.opener.browser;
        if !self.alive(opener) {
            denied(opener.site, DenyReason::Closed, &request.url);
            return NewWindowDecision::Deny(DenyReason::Closed);
        }
        if !self.state.guard().in_front(opener) {
            denied(opener.site, DenyReason::Background, &request.url);
            return NewWindowDecision::Deny(DenyReason::Background);
        }
        match new_window_rule(&request, google_account_page) {
            // A window of the sign-in's page opens in its place.
            Verdict::Popup if self.state.guard().is_hand(opener) => {
                let _ = self.dispatch(opener, BrowserAction::Navigate(request.url));
                NewWindowDecision::Deny(DenyReason::TooManyPopups)
            }
            Verdict::Popup => {
                let Some(id) = self.state.with(|state| state.views.open_popup(opener)) else {
                    denied(opener.site, DenyReason::TooManyPopups, &request.url);
                    return NewWindowDecision::Deny(DenyReason::TooManyPopups);
                };
                self.publish_page(opener.site);
                NewWindowDecision::Popup(id)
            }
            Verdict::External => {
                log::info!(target: "app_school::browser", "window to system browser site={:?} host={} path={}", opener.site, request.url.host_str().unwrap_or("-"), bare_path(&request.url));
                NewWindowDecision::External(request.url)
            }
            Verdict::Deny(reason) => {
                denied(opener.site, reason, &request.url);
                NewWindowDecision::Deny(reason)
            }
            Verdict::Allow | Verdict::SkipEntry | Verdict::ReloadAsGet => {
                denied(opener.site, DenyReason::Scheme, &request.url);
                NewWindowDecision::Deny(DenyReason::Scheme)
            }
        }
    }

    /// Records a load of `page` the rule table refused as its view's or
    /// popup's failure.
    fn refused(&self, page: PageId, failure: SchoolWebFailure) {
        let browser = page.browser;
        if self
            .state
            .with(|state| state.views.refused(browser, failure))
        {
            self.publish_page(browser.site);
        }
    }
}

/// Logs a refusal with the URL's scheme, host and bare path only: queries
/// and path parameters carry SSO tokens and personal data.
fn denied(site: SchoolSite, reason: DenyReason, url: &Url) {
    log::info!(
        target: "app_school::browser",
        "denied site={site:?} reason={reason:?} url={}://{}{}",
        url.scheme(),
        url.host_str().unwrap_or(""),
        bare_path(url)
    );
}
