//! Observations from wry's existing main-frame callbacks. No browser commands or school requests.
use crate::{school_browser_native::NativeBrowser, school_web::NativeWebview};
use app_core::school_browser::{BrowserId, DocumentTiming, PageKind, ViewFact};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Weak,
};
use tauri::webview::PageLoadEvent;
use url::Url;

#[derive(Clone)]
pub(crate) struct DocumentObserver {
    view: BrowserId,
    native: Weak<NativeBrowser>,
    sequence: Arc<AtomicU64>,
}

impl DocumentObserver {
    pub(crate) fn new(view: BrowserId, native: Weak<NativeBrowser>) -> Self {
        Self {
            view,
            native,
            sequence: Arc::new(AtomicU64::new(0)),
        }
    }

    fn report(&self, document: Option<u64>, fact: ViewFact) {
        if let Some(listener) = self.native.upgrade().and_then(|n| n.listener()) {
            listener.view_observed(self.view, document, fact);
        }
    }

    pub(crate) fn observe(&self, event: PageLoadEvent, url: &Url) -> Option<u64> {
        let sequence = self.sequence.fetch_add(1, Ordering::AcqRel) + 1;
        if !matches!(url.scheme(), "http" | "https") {
            return None;
        }
        let page = PageKind::of(self.view.site, url);
        if event == PageLoadEvent::Started {
            // WKWebView didCommitNavigation / WebView2 ContentLoading. Neither
            // callback in wry carries a native navigation identifier.
            self.report(None, ViewFact::DocumentStarted { page });
            return None;
        }
        self.report(Some(sequence), ViewFact::DocumentFinished { page });
        Some(sequence)
    }

    pub(crate) fn sample(&self, webview: &NativeWebview, url: &Url, sequence: u64) {
        if !DocumentTiming::supports(url) {
            return;
        }
        let Ok(expected) = serde_json::to_string(url.as_str()) else {
            return;
        };
        let script = format!("({})({expected})", include_str!("school_web_timing.js"));
        let observer = self.clone();
        let _ = webview.eval_with_callback(script, move |json| {
            if observer.sequence.load(Ordering::Acquire) == sequence {
                if let Ok(timing) = serde_json::from_str::<DocumentTiming>(&json) {
                    observer.report(Some(sequence), ViewFact::DocumentTiming { timing });
                }
            }
        });
    }
}
