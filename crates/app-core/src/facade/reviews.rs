//! The anonymous identity and course reviews: opening them with the shell's
//! ports and passing them actions.
use super::Core;
use crate::{
    course_reviews::{Anonymous, CourseReviews, ReviewAction, ReviewAnswer, ReviewError},
    identity::{
        IdentityAction, IdentityAnswer, IdentityError, IdentityService, IdentitySignIn, COPY_NAME,
    },
};
use app_infra::vault::SecretVault;
use app_rules::error::Coded;
use app_school::moodle::PrivateFile;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

impl Core {
    /// Once only, before the driver starts; if they cannot open, both answer
    /// `unavailable` and the rest of the app runs on.
    pub fn open_course_reviews(
        &self,
        vault: Arc<dyn SecretVault>,
        sign_in: Option<IdentitySignIn>,
    ) {
        let copy = PrivateFile::new(self.moodle.clone(), self.sessions.clone(), COPY_NAME);
        match IdentityService::new(vault, sign_in, copy) {
            Ok(identity) => {
                let identity = Arc::new(identity);
                let hints = self.sync.hints();
                let reviews = Arc::new(CourseReviews::new(
                    identity.clone(),
                    self.store.clone(),
                    self.finder.clone(),
                    move || hints.duties_changed(),
                ));
                self.sync.register(reviews.clone());
                let _ = self
                    .anonymous
                    .set(Arc::new(Anonymous { identity, reviews }));
            }
            Err(error) => app_infra::diagnostics::report("course-reviews", &error),
        }
    }

    pub(crate) fn anonymous(&self) -> Result<&Arc<Anonymous>, IdentityError> {
        self.anonymous.get().ok_or(IdentityError::Unavailable)
    }

    /// One anonymous identity action; see `IdentityAction`. Deleting the
    /// identity opens behind the device check.
    /// `cancel` ends a sign-in the person closed.
    pub async fn identity(
        &self,
        action: IdentityAction,
        cancel: CancellationToken,
    ) -> Result<IdentityAnswer, IdentityError> {
        let anonymous = self.anonymous()?;
        let had = anonymous.identity.held().is_ok();
        if had && matches!(action, IdentityAction::Delete) {
            self.owner_gate.pass().await?;
            anonymous.reviews.take_back_unsent().await?;
        }
        let answer = anonymous.identity.act(action, cancel).await?;
        let has = anonymous.identity.held().is_ok();
        if had && anonymous.identity.gone() {
            if let Err(error) = anonymous.reviews.forget_on_device() {
                log::warn!("[course-reviews] {}", error.code().name());
            }
        } else if has && !had {
            anonymous.reviews.identity_changed();
        }
        Ok(answer)
    }

    /// One course review action; see `ReviewAction`. What shows the person's
    /// own reviews proves who wrote them, so it opens behind the device check,
    /// as does deleting one.
    pub async fn course_reviews(&self, action: ReviewAction) -> Result<ReviewAnswer, ReviewError> {
        let reviews = &self.anonymous()?.reviews;
        reviews.load_own(&action).await?;
        if reviews.touches_own(&action) {
            self.owner_gate.pass().await?;
        }
        reviews.act(action).await
    }
}
