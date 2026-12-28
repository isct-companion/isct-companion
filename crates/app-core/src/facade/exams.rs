//! Past exams: opening the ScienceTokyoExam client and passing it actions. The
//! demo scene answers from its own sittings.
use super::Core;
use crate::exam_share::{ExamAction, ExamAnswer, ExamError};
#[cfg(not(feature = "demo"))]
use crate::{
    events::{CoreEvent, EventSink},
    exam_share::{ExamShare, ExamSignIn},
};
#[cfg(not(feature = "demo"))]
use app_infra::vault::SecretVault;
use std::path::Path;
#[cfg(not(feature = "demo"))]
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

impl Core {
    /// Open the ScienceTokyoExam client with the shell's vault and, where
    /// the build has an OAuth client, its sign-in port. Its files live in the
    /// data folder's `exam-share`. Once only; if it cannot open, past exams
    /// answer `unavailable` and the rest of the app runs on.
    #[cfg(not(feature = "demo"))]
    pub fn open_exam_share(
        &self,
        vault: Arc<dyn SecretVault>,
        sign_in: Option<ExamSignIn>,
        version: String,
    ) {
        let events = self.events.clone();
        let changed = Arc::new(move |account| {
            if let Some(events) = &events {
                let _ = events.emit(CoreEvent::ExamAccount(account));
            }
        });
        match ExamShare::new(
            vault,
            self.store.paths().root().join("exam-share"),
            version,
            sign_in,
            changed,
        ) {
            Ok(service) => {
                let _ = self.exam_share.set(Arc::new(service));
            }
            Err(error) => log::error!("[exam-share] could not open: {error}"),
        }
    }

    /// One ScienceTokyoExam action; see `ExamAction`. The demo scene
    /// answers from its own sittings without the service.
    #[cfg(feature = "demo")]
    pub async fn exam_share(
        &self,
        action: ExamAction,
        _cancel: CancellationToken,
    ) -> Result<ExamAnswer, ExamError> {
        crate::exam_share::demo::act(action, &self.store)
    }

    /// One ScienceTokyoExam action; see `ExamAction`.
    #[cfg(not(feature = "demo"))]
    pub async fn exam_share(
        &self,
        action: ExamAction,
        cancel: CancellationToken,
    ) -> Result<ExamAnswer, ExamError> {
        let service = self.exam_share.get().ok_or(ExamError::Unavailable)?;
        let typed = match &action {
            ExamAction::Search { query } => Some(query.clone()),
            _ => None,
        };
        let answer = service.act(action, cancel.clone(), &self.store).await?;
        let nothing = matches!(&answer, ExamAnswer::Subjects(subjects) if subjects.is_empty());
        let Some(typed) = typed.filter(|_| nothing) else {
            return Ok(answer);
        };
        match self.as_printed(typed).await {
            Some(query) => {
                let again = ExamAction::Search { query };
                service.act(again, cancel, &self.store).await
            }
            None => Ok(answer),
        }
    }

    /// `typed` as the course catalog prints it, by the course finder's own
    /// rules, for a search the service answers. Off the async workers: the
    /// first search of a run builds the catalog.
    #[cfg(not(feature = "demo"))]
    async fn as_printed(&self, typed: String) -> Option<String> {
        let (store, finder) = (self.store.clone(), self.finder.clone());
        let printed = tokio::task::spawn_blocking(move || {
            let (workspace, ..) = store.view(&["settings"].into()).ok()?;
            let catalog = finder.viewed_catalog(&store, &workspace).ok()?;
            catalog.as_printed(&typed)
        });
        printed.await.ok().flatten()
    }

    /// The demo scene keeps no downloads: its sample exam is always at hand.
    #[cfg(feature = "demo")]
    pub async fn retain_open_exam(&self, _id: &str, _path: &Path) -> Result<bool, ExamError> {
        Ok(false)
    }

    /// Keep the already opened exam version for offline use, without contacting
    /// the service. Returns whether the download list changed.
    #[cfg(not(feature = "demo"))]
    pub async fn retain_open_exam(&self, id: &str, path: &Path) -> Result<bool, ExamError> {
        let service = self.exam_share.get().ok_or(ExamError::Unavailable)?;
        service.retain_open_copy(id, path).await
    }

    /// The demo scene's documents export under their own file names.
    #[cfg(feature = "demo")]
    pub async fn open_exam_export_name(&self, id: &str, _path: &Path) -> Result<String, ExamError> {
        crate::exam_share::demo::export_name(id)
    }

    /// The file name a copy of the opened exam version is exported under:
    /// the uploader's name, with the validated type's suffix when its own
    /// extension is not one that type allows.
    #[cfg(not(feature = "demo"))]
    pub async fn open_exam_export_name(&self, id: &str, path: &Path) -> Result<String, ExamError> {
        let service = self.exam_share.get().ok_or(ExamError::Unavailable)?;
        service.open_copy_export_name(id, path).await
    }

    /// Stop every ScienceTokyoExam action in flight, for shutdown.
    #[cfg(not(feature = "demo"))]
    pub fn cancel_exam_share(&self) {
        if let Some(service) = self.exam_share.get() {
            service.cancel();
        }
    }
}
