//! Files handed in on the LMS: queued for the page they are for, and the
//! activity whose page the person left.
use super::*;
use crate::browser::{DraftUpload, SubmissionError, SubmissionMessages};

impl SchoolBrowserEngine {
    #[cfg(any(feature = "desktop-workspaces", test))]
    pub fn prepare_submission(
        &self,
        raw: &str,
        files: Vec<app_rules::files::submission::SubmissionFile>,
        messages: SubmissionMessages,
    ) -> Result<String, SubmissionError> {
        let pending = crate::browser::submission::PendingSubmission::new(raw, files, messages)?;
        let url = pending.url.clone();
        let browser = {
            let mut state = self.0.state.guard();
            let browser = state
                .views
                .get(SchoolSite::ScienceLms)
                .filter(|view| !view.navigating())
                .map(|view| view.main())
                .filter(|main| {
                    let address = main.page().address();
                    address.is_some_and(|address| pending.matches(address))
                })
                .map(|main| main.id());
            state.submission = Some(pending);
            browser
        };
        if let Some(browser) = browser {
            self.0.inject_submission(browser, &url)?;
        }
        Ok(url)
    }

    /// Queues `files` for the LMS draft page `page` under a request of its
    /// own, whose page load alone takes them.
    pub fn prepare_draft_upload(
        &self,
        page: &str,
        files: Vec<app_rules::files::submission::SubmissionFile>,
        messages: SubmissionMessages,
    ) -> Result<DraftUpload, SubmissionError> {
        let mut pending =
            crate::browser::submission::PendingSubmission::new(page, files, messages)?;
        let upload = pending.scope_to_request()?;
        let expiry = upload.wait_for_expiry();
        let id = upload.id.clone();
        let browser = Arc::downgrade(&self.0);
        self.0.state.guard().submission = Some(pending);
        if !self.0.tasks.spawn_on(&self.0.runtime, async move {
            if expiry.await {
                if let Some(browser) = browser.upgrade() {
                    browser.state.with(|state| {
                        if state
                            .submission
                            .as_ref()
                            .is_some_and(|pending| pending.request == id)
                        {
                            state.submission = None;
                        }
                    });
                }
            }
        }) {
            self.cancel_submission(&upload.id);
            return Err(SubmissionError::Browser(
                "School browser has stopped".into(),
            ));
        }
        Ok(upload)
    }

    /// A departing page cancels its pending payload or its resident script.
    pub fn cancel_submission(&self, id: &str) {
        let browser = self.0.state.with(|state| {
            if state
                .submission
                .as_ref()
                .is_some_and(|pending| pending.request == id)
            {
                state.submission = None;
            }
            if state
                .active_submission
                .as_ref()
                .is_some_and(|(active, _)| active == id)
            {
                state.active_submission.take().map(|(_, browser)| browser)
            } else {
                None
            }
        });
        if let Some(browser) = browser {
            let _ = self
                .0
                .dispatch_eval(browser, crate::browser::submission::cancel_script(id));
        }
    }
}

impl Inner {
    pub(super) fn inject_submission(
        &self,
        browser: BrowserId,
        url: &str,
    ) -> Result<(), SubmissionError> {
        if browser.site != SchoolSite::ScienceLms {
            return Ok(());
        }
        let pending = {
            let mut state = self.state.guard();
            if state
                .submission
                .as_ref()
                .is_some_and(|pending| pending.expired())
            {
                state.submission = None;
            }
            if state
                .submission
                .as_ref()
                .is_some_and(|pending| pending.matches(url))
            {
                let pending = state.submission.take();
                if let Some(scoped) = pending.as_ref().filter(|pending| pending.scoped()) {
                    state.active_submission = Some((scoped.request.clone(), browser));
                }
                pending
            } else {
                None
            }
        };
        if let Some(pending) = pending {
            let result = pending.script().and_then(|script| {
                self.dispatch_eval(browser, script)
                    .map_err(|error| SubmissionError::Browser(error.to_string()))
            });
            pending.report_dispatch(result.is_ok());
            result?;
        }
        Ok(())
    }

    pub(super) fn left_hand_in(&self, activity: Option<u64>) {
        let Some((activity, hook)) = activity.zip(self.hand_in_left.guard().clone()) else {
            return;
        };
        let _entered = self.runtime.enter();
        self.tasks.spawn(async move {
            let _ = tokio::task::spawn_blocking(move || hook(activity)).await;
        });
    }
}
