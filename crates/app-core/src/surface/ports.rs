//! What a shell hands in: every trait it implements, and the types their
//! methods take and give. Nothing here acts. A type that is a value of a
//! subject of its own (`CoreEvent`, `CloudProvider`, `SchoolSite`) is listed
//! under that subject.

/// The ports of Core's deadline duties, handed in together.
pub use crate::facade::PlatformPorts;

/// What a port method gives back when it takes time.
pub use app_infra::http::BoxFuture;

// The secret vault: the system's keychain or credential store.
pub use app_infra::vault::{vault_item, SecretError, SecretVault, VAULT_SERVICE};

// The shell's event bridge.
pub use crate::events::{EventError, EventSink};

// The embedded school pages: the native web view, and what it reports.
pub use app_school::browser::{
    ActionId, BecameDownload, Browser, BrowserAction, BrowserCommand, BrowserError, BrowserFuture,
    BrowserId, BrowserListener, DenyReason, DownloadDisposition, History, LoadFailed, LoadFailure,
    NavigationDecision, NavigationKind, NavigationRequest, NewWindowDecision, NewWindowRequest,
    PageId, PageLoaded, PageScript, SchoolWebSurface, WindowFeatures,
};

// The web view's cookie store.
pub use app_infra::web_view::WebCookieRead;
#[cfg(not(feature = "volatile-web-sessions"))]
pub use app_school::session::read_cookie_info;
pub use app_school::session::{WebCookie, WebCookieSeed};

// The system browser an OAuth sign-in runs in, and the client it signs in for.
#[cfg(not(target_os = "ios"))]
pub use app_infra::oauth::code_exchange::installed_client;
pub use app_infra::oauth::{
    code_exchange::OAuthClient, BrowserCallback, NativeBrowserAuth, OAuthError,
};

// The clouds a copy of the person's data goes to: how one is reached, signed
// in to and read.
pub use app_jobs::cloud::{
    document::{
        CloudWorkspaceFile, DocumentError, DocumentFuture, ObjectStore, StoredObject,
        WorkspaceTransport,
    },
    google_drive::DriveAuthorization,
    CloudFuture, CloudServices, CloudSignIn, CloudTransport, CloudVersion,
};

// The system's notifications and, on phones, its reminder schedule.
pub use app_jobs::reminders::{NotificationSink, NotificationSinkError};
#[cfg(feature = "mobile-reminders")]
pub use app_jobs::reminders::{ReminderError, ReminderPort};
#[cfg(feature = "mobile-reminders")]
pub use app_rules::schedule::reminders::delivery::{
    ReminderDeliveryPlan, ReminderPortFacts, ReminderReceipt,
};
pub use app_rules::schedule::reminders::{content::NotificationContent, NotificationItem};

/// The home-screen widgets' storage.
pub use crate::widgets::{WidgetError, WidgetPort};

/// Where a scheduled export writes.
pub use app_jobs::exports::ScheduledExporter;

/// The device's check that its owner is there.
pub use crate::saved_secrets::{OwnerCheck, OwnerCheckError};

/// The desktop's MCP listener.
#[cfg(feature = "agent")]
pub use crate::agent_access::AgentListener;

// The campus VPN helper, and what the desktop shows of it.
#[cfg(feature = "campus-vpn")]
pub use app_school::vpn::{HelperReport, VpnCheck, VpnListener, VpnNotice, VpnPort};
