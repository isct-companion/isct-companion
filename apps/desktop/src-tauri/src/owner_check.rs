//! The system's check that the device's owner is there, in front of every
//! saved secret (`app_core::saved_secrets`): Touch ID or the Mac's password,
//! and Windows Hello.
use app_core::{
    net::BoxFuture,
    saved_secrets::{OwnerCheck, OwnerCheckError},
};
use tauri::AppHandle;

#[cfg(target_os = "macos")]
use crate::owner_check_macos as native;
#[cfg(target_os = "windows")]
use crate::owner_check_windows as native;

pub(crate) struct DeviceOwner(pub(crate) AppHandle);

impl OwnerCheck for DeviceOwner {
    fn verify(&self) -> BoxFuture<'_, Result<(), OwnerCheckError>> {
        Box::pin(native::verify(&self.0))
    }
}
