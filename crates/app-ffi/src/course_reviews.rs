use crate::{
    json::{project, project_input},
    types::{IdentityAction, ReviewAction},
    Operation, OperationResult, SdkError, Session,
};
use app_core::identity::IdentitySignIn;
use std::sync::Arc;

/// The browser the identity's Google sign-in shows in: iOS's web
/// authentication session. The client is the identity project's own, which
/// Core pins at build time.
#[cfg(target_os = "ios")]
pub(crate) fn sign_in(
    session: Option<Arc<dyn crate::ports::NativeWebAuthSession>>,
) -> Option<IdentitySignIn> {
    Some(IdentitySignIn {
        browser: Arc::new(crate::ports::BrowserAuth(session?)),
    })
}

/// The browser the identity's Google sign-in opens, answered on Core's
/// loopback.
#[cfg(not(target_os = "ios"))]
pub(crate) fn sign_in(
    opener: Option<Arc<dyn crate::ports::NativeBrowserOpener>>,
) -> Option<IdentitySignIn> {
    Some(IdentitySignIn {
        browser: Arc::new(crate::ports::BrowserAuth(opener?)),
    })
}

#[uniffi::export]
impl Session {
    pub fn identity(&self, action: IdentityAction) -> Result<Arc<Operation>, SdkError> {
        self.start(true, move |inner, cancel| async move {
            let answer = inner.core.identity(project_input(action)?, cancel).await?;
            Ok(OperationResult::Identity {
                answer: project(answer)?,
            })
        })
    }

    pub fn course_reviews(&self, action: ReviewAction) -> Result<Arc<Operation>, SdkError> {
        self.start(true, move |inner, _| async move {
            let answer = inner.core.course_reviews(project_input(action)?).await?;
            Ok(OperationResult::CourseReviews {
                answer: project(answer)?,
            })
        })
    }
}
