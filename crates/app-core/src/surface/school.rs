//! The school: its sites, the person's accounts and their sessions, and the
//! school pages shown inside the app.

pub use app_rules::school::{
    network::{is_science_tokyo_address, is_science_tokyo_x_address},
    site::{school_site_name_key, SchoolSite},
};

// The accounts: what is saved, and reading a pasted OTP setup or Matrix.
pub use crate::facade::CredentialMutationError;
pub use app_school::session::auth::{
    import_otp, otp_draft_text, parse_matrix_text, MatrixPaste, OtpImportAccount, OtpImportError,
    SchoolAuthError, SchoolAuthProfile, SchoolAuthService, SchoolCredentialStatus,
    SchoolCredentials, SchoolOtpCode, STATUS_FILE,
};

// How each account's sign-in stands.
pub use app_school::session::{
    SchoolConnectOutcome, SchoolProfileSession, SchoolSessionProfiles, SchoolSessionSnapshot,
    SchoolSessionState, SchoolSignInProblem, SchoolSignInProblemKind, SignInPresentation,
    SignInRecovery,
};

// The pages: opening one, what the person sees of it, and where links lead.
pub use app_infra::web_view::{attachment_shown_in_place, browsing_url, download_permitted};
#[cfg(not(feature = "volatile-web-sessions"))]
pub use app_school::browser::identity_pages;
pub use app_school::{
    browser::{
        browsing_target, kyomu_guide::GuideItem, SchoolBrowserEngine, SchoolBrowserError,
        SchoolOtpIntent, SchoolWebEntry, SchoolWebPage, SchoolWebResult, SchoolWebTarget,
    },
    session::address::is_school_domain,
};

// A file a page hands over, for a shell whose web view cannot download it.
pub use app_school::files::{
    downloads::FetchError,
    handed_over::{SchoolFile, SchoolFileRequest},
};
