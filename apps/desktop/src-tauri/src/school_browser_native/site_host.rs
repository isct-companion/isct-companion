//! What the platform host reports of a site's view and its popups, on its way
//! to Core.
use super::*;

/// The shell side of the platform host for one site's view and its popups:
/// what the host reports goes to Core through here. Every call arrives on
/// the main thread.
pub(crate) struct SiteHost {
    pub(super) native: Weak<NativeBrowser>,
    /// For the WebKit host's own saves and popup downloads.
    #[cfg(target_os = "macos")]
    pub(super) site: SchoolSite,
}

impl SiteHost {
    /// Whether `view`'s page may raise a dialog: Core's foreground owner.
    pub(crate) fn can_present_ui(&self, view: BrowserId) -> bool {
        self.native
            .upgrade()
            .and_then(|native| native.listener())
            .is_some_and(|listener| listener.can_present_ui(view))
    }

    /// Tells the page a native modal is up; the returned closure says it
    /// went away.
    pub(crate) fn dialog_opened(&self) -> Box<dyn Fn()> {
        use tauri::Emitter;
        let app = self.native.upgrade().and_then(|native| native.app().ok());
        if let Some(app) = &app {
            let _ = app.emit_to("main", "school-native-modal", true);
        }
        Box::new(move || {
            if let Some(app) = &app {
                let _ = app.emit_to("main", "school-native-modal", false);
            }
        })
    }

    pub(crate) fn navigation(&self, view: BrowserId, request: Request) -> NavigationDecision {
        let Some(native) = self.native.upgrade() else {
            return NavigationDecision::Deny(DenyReason::Closed);
        };
        let (Some(page), Some(listener)) = (native.current_page(view), native.listener()) else {
            return NavigationDecision::Deny(DenyReason::Closed);
        };
        listener.decide_navigation(NavigationRequest {
            page,
            url: request.url,
            main_frame: request.main_frame,
            kind: request.kind,
            user_gesture: request.user_gesture,
            elsewhere: request.elsewhere,
        })
    }

    pub(crate) fn new_window(
        &self,
        opener: BrowserId,
        request: Request,
        name: Option<String>,
        features: WindowFeatures,
    ) -> NewWindowDecision {
        let Some(native) = self.native.upgrade() else {
            return NewWindowDecision::Deny(DenyReason::Closed);
        };
        let (Some(page), Some(listener)) = (native.current_page(opener), native.listener()) else {
            return NewWindowDecision::Deny(DenyReason::Closed);
        };
        let decision = listener.new_window(NewWindowRequest {
            opener: page,
            url: request.url,
            kind: request.kind,
            user_gesture: request.user_gesture,
            name,
            features,
        });
        if let NewWindowDecision::Popup(id) = decision {
            native.popup_opened(id);
        }
        decision
    }

    pub(crate) fn loaded(&self, view: BrowserId, url: Url) {
        if let Some(native) = self.native.upgrade() {
            native.loaded(view, url);
        }
    }

    /// Where the view's or popup's own history can go from its page.
    pub(crate) fn history(&self, view: BrowserId, back: bool, forward: bool) {
        if let Some(listener) = self.native.upgrade().and_then(|native| native.listener()) {
            listener.history_changed(view, History { back, forward });
        }
    }

    pub(crate) fn failed(
        &self,
        view: BrowserId,
        url: Option<Url>,
        reason: LoadFailure,
        message: String,
    ) {
        let Some(native) = self.native.upgrade() else {
            return;
        };
        if let (Some(page), Some(listener)) = (native.next_page(view), native.listener()) {
            listener.load_failed(LoadFailed {
                page,
                cause: None,
                url,
                reason,
                message,
            });
        }
    }

    /// The popup's page closed it (`window.close()`).
    pub(crate) fn popup_closed(&self, popup: BrowserId) {
        if let Some(native) = self.native.upgrade() {
            native.popup_gone(popup);
        }
    }

    pub(crate) fn open_external(&self, url: Url) {
        if let Some(app) = self.native.upgrade().and_then(|native| native.app().ok()) {
            let _ = app.opener().open_url(url.as_str(), None::<&str>);
        }
    }

    /// `view`'s navigation became a download, shown in place or saved;
    /// `had_page` when the view had committed a page before.
    pub(crate) fn became_download(&self, view: BrowserId, had_page: bool, shown: bool) {
        let Some(native) = self.native.upgrade() else {
            return;
        };
        if let (Some(page), Some(listener)) = (native.current_page(view), native.listener()) {
            listener.became_download(BecameDownload {
                page,
                had_page,
                disposition: if shown {
                    DownloadDisposition::Shown
                } else {
                    DownloadDisposition::Saved
                },
            });
        }
    }

    pub(crate) fn app(&self) -> Option<AppHandle> {
        self.native.upgrade().and_then(|native| native.app().ok())
    }

    #[cfg(windows)]
    pub(crate) fn native(&self) -> Weak<NativeBrowser> {
        self.native.clone()
    }
}

/// What only the WebKit host reports: the PDF viewer's saves, the sign-in
/// sheet, and popups' downloads, which it writes itself.
#[cfg(target_os = "macos")]
impl SiteHost {
    pub(crate) fn save(&self, data: crate::school_webkit::SavedData) {
        if let Some(native) = self.native.upgrade() {
            if let Ok(app) = native.app() {
                native.downloads.save_viewer_data(&app, self.site, data);
            }
        }
    }

    /// The sign-in sheet's words, in the app's language.
    pub(crate) fn sign_in_text(&self) -> &'static crate::native_text::SignInText {
        crate::native_text::sign_in(self.app().as_ref())
    }

    /// Where a file a popup downloads is written; `None` refuses it.
    pub(crate) fn download_destination(
        &self,
        url: Option<Url>,
        suggested: &str,
    ) -> Option<std::path::PathBuf> {
        let native = self.native.upgrade()?;
        let app = native.app().ok()?;
        native
            .downloads
            .popup_destination(&app, self.site, url.as_ref(), suggested)
    }

    pub(crate) fn download_finished(&self, path: std::path::PathBuf, saved: bool) {
        if let Some(native) = self.native.upgrade() {
            if let Ok(app) = native.app() {
                native
                    .downloads
                    .popup_finished(&app, self.site, path, saved);
            }
        }
    }
}
