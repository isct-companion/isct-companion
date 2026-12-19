//! App updates: which version this build is, which is published, and how the
//! desktop's last installation ended.

#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub use app_jobs::public::updates::DESKTOP_LISTING;
pub use app_jobs::public::updates::{
    automatic_updates, last_install, AppUpdate, AppUpdateError, InstallPhase, InstallRecord,
    LastInstall,
};
pub use app_local::store::announcements::set_app_version;
