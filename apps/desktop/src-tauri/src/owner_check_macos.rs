//! macOS half of `owner_check`: LocalAuthentication, which asks for Touch ID
//! or Apple Watch and offers the account password instead.
use app_core::saved_secrets::OwnerCheckError;
use block2::RcBlock;
use objc2::runtime::Bool;
use objc2_foundation::{NSError, NSString};
use objc2_local_authentication::{LAContext, LAError, LAPolicy};
use std::cell::Cell;
use tauri::AppHandle;
use tokio::sync::oneshot;

pub(crate) async fn verify(app: &AppHandle) -> Result<(), OwnerCheckError> {
    ask(crate::native_text::current(app).verify_owner)
        .await
        .map_err(|_| OwnerCheckError::Failed("the system gave no answer".into()))?
}

/// `reason` completes the system's own sentence, "IsctCompanion is trying to".
fn ask(reason: &str) -> oneshot::Receiver<Result<(), OwnerCheckError>> {
    let (answer, answered) = oneshot::channel();
    // SAFETY: a new context has no requirements, and it may be used from any
    // thread.
    let context = unsafe { LAContext::new() };
    let asked = context.clone();
    let answer = Cell::new(Some(answer));
    let reply = RcBlock::new(move |confirmed: Bool, error: *mut NSError| {
        // The prompt closes when its context goes, so the reply keeps it.
        let _ = &asked;
        // SAFETY: the system passes an error that lives through this call,
        // or null.
        let result = outcome(confirmed.as_bool(), unsafe { error.as_ref() });
        if let Some(answer) = answer.take() {
            let _ = answer.send(result);
        }
    });
    // SAFETY: the policy is one the system defines, the reason is not empty,
    // and the reply is called once, on a queue of the system's.
    unsafe {
        context.evaluatePolicy_localizedReason_reply(
            LAPolicy::DeviceOwnerAuthentication,
            &NSString::from_str(reason),
            &reply,
        );
    }
    answered
}

fn outcome(confirmed: bool, error: Option<&NSError>) -> Result<(), OwnerCheckError> {
    if confirmed {
        return Ok(());
    }
    let Some(error) = error else {
        return Err(OwnerCheckError::Failed("not confirmed".into()));
    };
    Err(match LAError(error.code()) {
        LAError::UserCancel | LAError::SystemCancel | LAError::AppCancel => {
            OwnerCheckError::Cancelled
        }
        LAError::PasscodeNotSet => OwnerCheckError::NoDeviceLock,
        LAError(code) => OwnerCheckError::Failed(format!("LAError {code}")),
    })
}
