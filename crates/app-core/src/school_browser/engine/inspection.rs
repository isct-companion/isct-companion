use super::super::policy::lms_page_path;
use super::operation::Landing;
use super::{BrowserId, Guarded, SchoolBrowserEngine, SchoolBrowserError, SchoolSite};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, time::Instant};
use url::Url;

/// All timestamps share one monotonic origin for the lifetime of this browser.
pub(super) struct Inspection {
    origin: Instant,
    operations: VecDeque<WebOperation>,
    events: VecDeque<ViewEvent>,
}

impl Default for Inspection {
    fn default() -> Self {
        Self {
            origin: Instant::now(),
            operations: VecDeque::new(),
            events: VecDeque::new(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) enum WebPhase {
    Queued,
    Started,
    Navigating,
    PreparingIdentity,
    SignedIn,
    IdentityReady,
    IdentityWritten,
    SigningIn,
    Ended,
    Failed,
    Cancelled,
    Superseded,
    TimedOut,
    Dispatched,
}

impl WebPhase {
    fn terminal(self) -> bool {
        matches!(
            self,
            Self::Ended
                | Self::Failed
                | Self::Cancelled
                | Self::Superseded
                | Self::TimedOut
                | Self::Dispatched
        )
    }
}

#[derive(Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Milestone {
    phase: WebPhase,
    at_ms: u64,
}

#[derive(Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WebOperation {
    pub operation_id: u64,
    site: SchoolSite,
    view_generation: Option<u64>,
    started_ms: u64,
    elapsed_ms: u64,
    phase: WebPhase,
    milestones: Vec<Milestone>,
}

#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PageKind {
    SignIn,
    School,
    Handoff,
    Other,
}

impl PageKind {
    pub fn of(site: SchoolSite, url: &Url) -> Self {
        match Landing::of(site, url) {
            Some(Landing::SignIn) => Self::SignIn,
            None => Self::Handoff,
            _ if SchoolSite::for_url(url.as_str()) == Some(site) => Self::School,
            _ => Self::Other,
        }
    }
}

/// Milliseconds since the final document's own navigation start, except for the
/// explicitly named durations. Browsers may withhold paint or cross-origin timings.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DocumentTiming {
    pub sampled_ms: u64,
    pub document_hidden: bool,
    pub dns_ms: u64,
    pub connect_ms: u64,
    pub tls_ms: Option<u64>,
    pub request_start_ms: u64,
    pub response_start_ms: u64,
    pub response_end_ms: u64,
    pub dom_content_loaded_ms: u64,
    pub load_end_ms: Option<u64>,
    pub first_contentful_paint_ms: Option<u64>,
    pub resource_count: u64,
    pub longest_resource: Option<ResourceTiming>,
}

impl DocumentTiming {
    /// Read-only Navigation Timing on the LMS landing pages people open from the
    /// app. Never evaluate the probe on an identity, hand-off or submission form.
    pub fn supports(url: &Url) -> bool {
        lms_page_path(url).is_some_and(|path| {
            matches!(
                path,
                "" | "my/" | "course/view.php" | "mod/assign/view.php" | "mod/quiz/view.php"
            )
        }) && url
            .query_pairs()
            .all(|(k, _)| matches!(k.as_ref(), "id" | "lang" | "redirect" | "section"))
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ResourceTiming {
    pub kind: ResourceKind,
    pub same_origin: bool,
    pub duration_ms: u64,
    pub end_ms: u64,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ResourceKind {
    Script,
    Css,
    Link,
    Image,
    Fetch,
    Frame,
    Other,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ViewFact {
    DocumentStarted { page: PageKind },
    DocumentFinished { page: PageKind },
    DocumentTiming { timing: DocumentTiming },
    Cover { covered: bool },
    Visibility { shown: bool },
    LoadFailed { reason: super::LoadFailure },
}

#[derive(Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ViewEvent {
    at_ms: u64,
    view_generation: u64,
    site: SchoolSite,
    /// A finish callback and its optional metrics share this sample id. A start
    /// callback has no matching native navigation id in wry.
    document: Option<u64>,
    fact: ViewFact,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WebStatus {
    /// The presenter currently on screen, even when looking up an older operation.
    current_site: Option<SchoolSite>,
    covered: bool,
    /// Last successful native show or hide for the current site's resident view.
    native_shown: Option<bool>,
    current_page: Option<PageKind>,
    operation: Option<WebOperation>,
    /// Observations of a view, never attributed to an operation by URL or arrival order.
    view_events: Vec<ViewEvent>,
}

impl Inspection {
    fn now(&self) -> u64 {
        self.origin.elapsed().as_millis() as u64
    }

    pub(super) fn begin(&mut self, id: u64, site: SchoolSite, phase: WebPhase) {
        let at_ms = self.now();
        if self.operations.len() >= 32 {
            let oldest_finished = self.operations.iter().position(|op| op.phase.terminal());
            self.operations.remove(oldest_finished.unwrap_or(0));
        }
        self.operations.push_back(WebOperation {
            operation_id: id,
            site,
            view_generation: None,
            started_ms: at_ms,
            elapsed_ms: 0,
            phase,
            milestones: vec![Milestone { phase, at_ms }],
        });
        log::info!(target: "app_core::school_browser", "web operation {id} site={site:?} phase={phase:?} at_ms={at_ms}");
    }

    pub(super) fn started(&mut self, id: u64, browser: BrowserId) {
        if self.operations.iter().any(|op| op.operation_id == id) {
            self.mark(id, WebPhase::Started);
        } else {
            self.begin(id, browser.site, WebPhase::Started);
        }
        if let Some(op) = self.operations.iter_mut().find(|op| op.operation_id == id) {
            op.view_generation = Some(browser.generation);
        }
    }

    pub(super) fn mark(&mut self, id: u64, phase: WebPhase) {
        let at_ms = self.now();
        if let Some(op) = self.operations.iter_mut().find(|op| op.operation_id == id) {
            if op.phase.terminal() {
                return;
            }
            op.elapsed_ms = at_ms - op.started_ms;
            op.phase = phase;
            op.milestones.push(Milestone { phase, at_ms });
            log::info!(target: "app_core::school_browser", "web operation {id} phase={phase:?} elapsed_ms={}", op.elapsed_ms);
        }
    }

    pub(super) fn observe(&mut self, browser: BrowserId, document: Option<u64>, fact: ViewFact) {
        let at_ms = self.now();
        log::info!(target: "app_core::school_browser", "web view={} site={:?} document={document:?} at_ms={at_ms} {fact:?}", browser.generation, browser.site);
        if self.events.len() == 128 {
            self.events.pop_front();
        }
        self.events.push_back(ViewEvent {
            at_ms,
            view_generation: browser.generation,
            site: browser.site,
            document,
            fact,
        });
    }
}

impl super::Inner {
    pub(super) fn mark(&self, id: u64, phase: WebPhase) {
        self.state.guard().inspection.mark(id, phase);
    }
}

impl SchoolBrowserEngine {
    pub fn web_status(&self, id: Option<u64>) -> Result<WebStatus, SchoolBrowserError> {
        self.0.state.with(|s| {
            let records = &s.inspection;
            let operation = match id {
                Some(id) => Some(
                    records
                        .operations
                        .iter()
                        .find(|op| op.operation_id == id)
                        .ok_or_else(|| {
                            SchoolBrowserError::InvalidInput(
                                "Unknown school web operation in this app session.".into(),
                            )
                        })?,
                ),
                None => records
                    .operations
                    .iter()
                    .rev()
                    .find(|op| Some(op.site) == s.browsing),
            };
            let front = s
                .browsing
                .and_then(|site| s.front(site, self.0.capabilities.inline_popups));
            let current_page = front.and_then(|view| {
                s.known_url(view)
                    .and_then(|url| Url::parse(&url).ok())
                    .map(|url| PageKind::of(view.site, &url))
            });
            let site = operation.map(|op| op.site).or(s.browsing);
            let mut view_events = Vec::new();
            for event in records.events.iter().filter(|e| Some(e.site) == site) {
                if let Some(op) = operation.filter(|_| id.is_some()) {
                    if op.view_generation != Some(event.view_generation)
                        || event.at_ms < op.started_ms
                    {
                        continue;
                    }
                    // A finished document's timing can arrive just after the operation ends.
                    if op.phase.terminal() && event.at_ms > op.started_ms + op.elapsed_ms {
                        let sampled_finish = matches!(event.fact, ViewFact::DocumentTiming { .. })
                            && view_events.iter().any(|e: &ViewEvent| {
                                e.document == event.document
                                    && matches!(e.fact, ViewFact::DocumentFinished { .. })
                            });
                        if !sampled_finish {
                            continue;
                        }
                    }
                }
                view_events.push(event.clone());
            }
            let mut operation = operation.cloned();
            if let Some(op) = operation.as_mut().filter(|op| !op.phase.terminal()) {
                op.elapsed_ms = records.now() - op.started_ms;
            }
            Ok(WebStatus {
                current_site: s.browsing,
                covered: s
                    .browsing
                    .and_then(|site| s.views.get(&site))
                    .is_some_and(|v| v.wants_cover()),
                native_shown: s.browsing.and_then(|site| s.views.get(&site)?.native_shown),
                current_page,
                operation,
                view_events,
            })
        })
    }
}
