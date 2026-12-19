//! The web view port (`app_infra::web_view`) over the school's sites.
use app_infra::web_view;
use app_rules::school::site::SchoolSite;

pub use web_view::{
    ActionId, Browser, BrowserError, BrowserFuture, BrowserListener, DenyReason,
    DownloadDisposition, FailedLoad as SchoolWebFailure, History, LoadFailure, NavigationDecision,
    NavigationKind, PageScript, WindowFeatures,
};

pub type BrowserId = web_view::BrowserId<SchoolSite>;
pub type PageId = web_view::PageId<SchoolSite>;
pub type BrowserAction = web_view::BrowserAction<SchoolSite>;
pub type BrowserCommand = web_view::BrowserCommand<SchoolSite>;
pub type PageLoaded = web_view::PageLoaded<SchoolSite>;
pub type LoadFailed = web_view::LoadFailed<SchoolSite>;
pub type NavigationRequest = web_view::NavigationRequest<SchoolSite>;
pub type NewWindowRequest = web_view::NewWindowRequest<SchoolSite>;
pub type NewWindowDecision = web_view::NewWindowDecision<SchoolSite>;
pub type BecameDownload = web_view::BecameDownload<SchoolSite>;
/// The app screen currently presenting a resident school view.
pub type SchoolWebSurface = web_view::Surface<SchoolSite>;
