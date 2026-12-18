//! Core's handle on the anonymous identity and course reviews.
use super::{CourseReviews, ReviewAction, ReviewAnswer, ReviewError};
use crate::{
    facade::Core,
    identity::{IdentityAction, IdentityAnswer, IdentityError, IdentityService, IdentitySignIn},
    ports::SecretVault,
};
use std::sync::{Arc, OnceLock};

pub struct Anonymous {
    identity: Arc<IdentityService>,
    reviews: CourseReviews,
}

pub(crate) type AnonymousSlot = Arc<OnceLock<Arc<Anonymous>>>;

impl Anonymous {
    /// A full reset of this device.
    pub(crate) fn forget_on_device(&self) -> Result<(), ReviewError> {
        self.identity.forget_on_device()?;
        self.reviews.forget_on_device()
    }
}

impl Core {
    pub fn open_course_reviews(&self, vault: Arc<dyn SecretVault>, sign_in: Option<IdentitySignIn>) {
        match IdentityService::new(vault, sign_in) {
            Ok(identity) => {
                let identity = Arc::new(identity);
                let reviews = CourseReviews::new(identity.clone(), self.store.paths().root().join("course-reviews"));
                let _ = self.anonymous.set(Arc::new(Anonymous { identity, reviews }));
            }
            Err(error) => log::error!("[course-reviews] could not open: {error}"),
        }
    }

    fn anonymous(&self) -> Result<&Arc<Anonymous>, IdentityError> {
        self.anonymous.get().ok_or(IdentityError::Unavailable)
    }

    /// One anonymous identity action; see `IdentityAction`.
    /// `cancel` ends a sign-in the person closed.
    pub async fn identity(
        &self,
        action: IdentityAction,
        cancel: tokio_util::sync::CancellationToken,
    ) -> Result<IdentityAnswer, IdentityError> {
        self.anonymous()?.identity.act(action, cancel).await
    }

    /// The 12 recovery words, for a shell that passed the device's owner
    /// check.
    pub fn identity_phrase(&self) -> Result<String, IdentityError> {
        self.anonymous()?.identity.phrase()
    }

    /// One course review action; see `ReviewAction`.
    pub async fn course_reviews(&self, action: ReviewAction) -> Result<ReviewAnswer, ReviewError> {
        let anonymous = self.anonymous()?;
        if matches!(action, ReviewAction::Mine) {
            self.owner_gate.pass().await?;
        }
        anonymous.reviews.act(action, &self.store).await
    }
}
