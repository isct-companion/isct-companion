//! Windows half of `owner_check`: Windows Hello, which offers its PIN beside
//! the face and fingerprint readers.
use app_core::saved_secrets::OwnerCheckError;
use tauri::{AppHandle, Manager};
use windows::{
    core::{factory, HSTRING},
    Security::Credentials::UI::{
        UserConsentVerificationResult as Answer, UserConsentVerifier,
        UserConsentVerifierAvailability as Availability,
    },
    Win32::{Foundation::HWND, System::WinRT::IUserConsentVerifierInterop},
};
use windows_future::IAsyncOperation;

pub(crate) async fn verify(app: &AppHandle) -> Result<(), OwnerCheckError> {
    let reason = crate::native_text::current(app).verify_owner;
    // Not `get_webview_window`, which finds none once a school page is open.
    let window = app
        .get_window("main")
        .and_then(|window| window.hwnd().ok())
        .map(|window| window.0 as isize)
        .ok_or_else(|| OwnerCheckError::Failed("the main window is gone".into()))?;
    // Each wait lasts as long as the prompt is open.
    tauri::async_runtime::spawn_blocking(move || ask(window, reason))
        .await
        .map_err(failed)?
}

fn failed(error: impl std::fmt::Display) -> OwnerCheckError {
    OwnerCheckError::Failed(error.to_string())
}

fn ask(window: isize, reason: &str) -> Result<(), OwnerCheckError> {
    let available = UserConsentVerifier::CheckAvailabilityAsync()
        .and_then(|operation| operation.join())
        .map_err(failed)?;
    match available {
        Availability::Available => {}
        Availability::DeviceNotPresent
        | Availability::NotConfiguredForUser
        | Availability::DisabledByPolicy => return Err(OwnerCheckError::NoDeviceLock),
        Availability(code) => return Err(failed(format!("Windows Hello availability {code}"))),
    }
    let prompt = factory::<UserConsentVerifier, IUserConsentVerifierInterop>().map_err(failed)?;
    // SAFETY: the handle is the app's main window. A window closed meanwhile
    // makes the call fail.
    let answer: IAsyncOperation<Answer> = unsafe {
        prompt.RequestVerificationForWindowAsync(
            HWND(window as *mut std::ffi::c_void),
            &HSTRING::from(reason),
        )
    }
    .map_err(failed)?;
    match answer.join().map_err(failed)? {
        Answer::Verified => Ok(()),
        Answer::Canceled => Err(OwnerCheckError::Cancelled),
        Answer::DeviceNotPresent | Answer::NotConfiguredForUser | Answer::DisabledByPolicy => {
            Err(OwnerCheckError::NoDeviceLock)
        }
        Answer(code) => Err(failed(format!("Windows Hello answer {code}"))),
    }
}
