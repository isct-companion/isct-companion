//! Files handed in on the LMS: queued for the page they are for, uploaded
//! into the draft area that page names, and the activity whose page the
//! person left.
use super::*;
use crate::browser::submission::{probed_draft, PendingSubmission};
use crate::browser::{DraftUpload, SubmissionError, SubmissionMessages};
use crate::moodle::submission::{LmsModule, UploadFile};
use tokio_util::sync::CancellationToken;

/// The upload a page took: reading its draft area, then the files going up.
pub(super) struct ActiveSubmission {
    request: String,
    /// The document whose draft area takes the files. Another document in
    /// its view, or the view closing, ends the upload.
    pub(super) page: PageId,
    /// The draft-area read in flight, and the upload waiting for it.
    probe: Option<(ActionId, PendingSubmission)>,
    cancel: CancellationToken,
}

impl ActiveSubmission {
    /// The upload waiting for `action`, its draft-area read in `page`.
    fn probing(&self, page: PageId, action: ActionId) -> Option<&PendingSubmission> {
        let (probe, pending) = self.probe.as_ref()?;
        (self.page == page && *probe == action).then_some(pending)
    }
}

impl State {
    /// Ends the upload a page took, if `ends` says so: stops it, frees the
    /// page's script, and drops what waited on it (the phone hears an error).
    /// Answers the view it was in.
    pub(super) fn end_submission(
        &mut self,
        ends: impl FnOnce(&ActiveSubmission) -> bool,
    ) -> Option<BrowserId> {
        let active = self.active_submission.take_if(|active| ends(active))?;
        active.cancel.cancel();
        if let Some((action, _)) = &active.probe {
            self.views.script_ended(active.page, *action);
        }
        Some(active.page.browser)
    }
}

impl SchoolBrowserEngine {
    #[cfg(any(feature = "desktop-workspaces", test))]
    pub fn prepare_submission(
        &self,
        raw: &str,
        module: LmsModule,
        files: Vec<UploadFile>,
        messages: SubmissionMessages,
    ) -> Result<String, SubmissionError> {
        let pending = PendingSubmission::new(raw, module, files, messages)?;
        let url = pending.url.clone();
        self.queue(pending)?;
        Ok(url)
    }

    /// Queues `files` for the LMS draft page `page` under a request of its
    /// own, whose page load alone takes them.
    pub fn prepare_draft_upload(
        &self,
        page: &str,
        module: LmsModule,
        files: Vec<UploadFile>,
        messages: SubmissionMessages,
    ) -> Result<DraftUpload, SubmissionError> {
        let mut pending = PendingSubmission::new(page, module, files, messages)?;
        let upload = pending.scope_to_request()?;
        self.queue(pending)?;
        Ok(upload)
    }

    /// Holds `pending` for its page until it expires; the page may already
    /// show.
    fn queue(&self, pending: PendingSubmission) -> Result<(), SubmissionError> {
        let (id, expires) = (pending.request.clone(), pending.expires());
        let browser = Arc::downgrade(&self.0);
        self.0.state.guard().submission = Some(pending);
        let expiry = async move {
            tokio::time::sleep_until(expires).await;
            let Some(browser) = browser.upgrade() else {
                return;
            };
            // Neither taken nor answered in time: a page that never loads, or
            // a draft-area read whose answer never comes.
            browser.state.with(|state| {
                if state
                    .submission
                    .as_ref()
                    .is_some_and(|pending| pending.request == id)
                {
                    state.submission = None;
                }
                state.end_submission(|active| active.request == id && active.probe.is_some());
            });
        };
        if !self.0.tasks.spawn_on(&self.0.runtime, expiry) {
            self.0.state.guard().submission = None;
            return Err(SubmissionError::Browser(
                "School browser has stopped".into(),
            ));
        }
        self.0.offer_submission();
        Ok(())
    }

    /// A departing page cancels its queued upload, or the one its page took.
    pub fn cancel_submission(&self, id: &str) {
        let browser = self.0.state.with(|state| {
            if state
                .submission
                .as_ref()
                .is_some_and(|pending| pending.request == id)
            {
                state.submission = None;
            }
            state.end_submission(|active| active.request == id)
        });
        if let Some(browser) = browser {
            let _ = self
                .0
                .dispatch_eval(browser, crate::browser::submission::cancel_script(id));
        }
    }
}

impl Inner {
    /// The queued upload goes to the LMS page it is for once that page shows
    /// and can run a script; until then it stays queued. Called on each LMS
    /// page load and each time the LMS page is published.
    pub(super) fn offer_submission(&self) {
        let action = ActionId(self.next_action.fetch_add(1, Ordering::Relaxed));
        let offered = self.state.with(|state| {
            if state
                .submission
                .as_ref()
                .is_some_and(|pending| pending.expired())
            {
                state.submission = None;
            }
            let pending = state.submission.as_ref()?;
            let main = state
                .views
                .get(SchoolSite::ScienceLms)
                .filter(|view| !view.navigating())?
                .main();
            let page = PageId {
                browser: main.id(),
                sequence: main.page().sequence(),
            };
            // `url`, not `address`: a view that has shown nothing yet already
            // has the address it was opened at.
            if main.page().failure().is_some()
                || !main.page().url().is_some_and(|url| pending.matches(url))
                || !state.views.evaluate(page, action)
            {
                return None;
            }
            let pending = state.submission.take()?;
            let script = pending.probe_script();
            state.end_submission(|_| true);
            state.active_submission = Some(ActiveSubmission {
                request: pending.request.clone(),
                page,
                probe: Some((action, pending)),
                cancel: CancellationToken::new(),
            });
            Some((page, script))
        });
        let Some((page, script)) = offered else {
            return;
        };
        if self
            .browser
            .dispatch(BrowserCommand {
                browser: page.browser,
                action,
                command: BrowserAction::EvalOnPage {
                    page,
                    script: PageScript(script),
                },
            })
            .is_err()
        {
            if let Some((pending, _, _)) = self.take_probe(page, action) {
                self.finish_submission(
                    &pending,
                    Err(SubmissionError::Browser(
                        "School browser has stopped".into(),
                    )),
                );
            }
        }
    }

    /// Another document in a view ends the upload the earlier one took: its
    /// draft area is no longer the one on screen.
    pub(super) fn submission_page_replaced(&self, page: PageId) {
        self.state.with(|state| {
            state.end_submission(|active| {
                active.page.browser == page.browser && active.page.sequence != page.sequence
            })
        });
    }

    pub(super) fn probing(&self, page: PageId, action: ActionId) -> bool {
        self.state.with(|state| {
            state
                .active_submission
                .as_ref()
                .is_some_and(|active| active.probing(page, action).is_some())
        })
    }

    pub(super) fn probe_allowed(&self, page: PageId, action: ActionId, url: &Url) -> bool {
        !self.tasks.is_closed()
            && self.state.with(|state| {
                state.views.script_allowed(page, action, url)
                    && state.active_submission.as_ref().is_some_and(|active| {
                        active
                            .probing(page, action)
                            .is_some_and(|pending| pending.matches(url.as_str()))
                    })
            })
    }

    /// The probe's upload, its stop signal, and whether the page still
    /// counted the script when it answered.
    fn take_probe(
        &self,
        page: PageId,
        action: ActionId,
    ) -> Option<(PendingSubmission, CancellationToken, bool)> {
        self.state.with(|state| {
            let active = state
                .active_submission
                .as_mut()
                .filter(|active| active.probing(page, action).is_some())?;
            let ended = state.views.script_ended(page, action);
            let (_, pending) = active.probe.take()?;
            Some((pending, active.cancel.clone(), ended))
        })
    }

    pub(super) fn probe_result(
        self: &Arc<Self>,
        page: PageId,
        action: ActionId,
        raw: Option<String>,
    ) {
        let Some((pending, cancel, ended)) = self.take_probe(page, action) else {
            return;
        };
        let Some(draft) = probed_draft(raw.as_deref()).filter(|_| ended) else {
            self.finish_submission(&pending, Err(SubmissionError::AssignmentUnavailable));
            return;
        };
        let owner = self.clone();
        let _entered = self.runtime.enter();
        self.tasks.spawn(async move {
            let result = tokio::select! {
                result = owner.upload(&pending, draft) => result,
                () = cancel.cancelled() => return,
            };
            owner.finish_submission(&pending, result);
        });
    }

    /// Uploads the files, answering the warning the page shows with them. A
    /// failed limits read only loses that warning.
    async fn upload(
        &self,
        pending: &PendingSubmission,
        draft: u64,
    ) -> Result<Option<String>, SubmissionError> {
        let permit = self.uploads.permit().map_err(SubmissionError::Upload)?;
        let remote = self.uploads.submission(&permit, pending.module).await;
        self.uploads
            .upload(&permit, draft, &pending.files)
            .await
            .map_err(SubmissionError::Upload)?;
        Ok(remote.ok().and_then(|remote| pending.over_limit(&remote)))
    }

    /// An upload that was ended meanwhile reports nothing.
    fn finish_submission(
        &self,
        pending: &PendingSubmission,
        result: Result<Option<String>, SubmissionError>,
    ) {
        let page = self.state.with(|state| {
            state
                .active_submission
                .take_if(|active| active.request == pending.request)
                .map(|active| active.page)
        });
        let Some(page) = page else {
            return;
        };
        let _ = self.dispatch_eval(page.browser, pending.finish_script(&result));
        pending.report(result.map(|_| ()));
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
