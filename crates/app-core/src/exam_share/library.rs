//! The person's materials: those saved and submitted at the service, and those
//! downloaded here.
use super::cache::{downloads, erase};
use super::remote::{present_all, RemoteDocument};
use super::*;

#[derive(Deserialize)]
struct Exams {
    exams: Vec<RemoteDocument>,
}

/// The materials the person saved.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    exam_ids: Vec<String>,
}

impl Saved {
    fn has(&self, id: &str) -> bool {
        self.exam_ids.iter().any(|saved| saved == id)
    }
}

/// What the service lists as the person's.
#[derive(Default)]
struct RemoteLibrary {
    saved: Vec<RemoteDocument>,
    submitted: Vec<RemoteDocument>,
}

impl Turn<'_> {
    pub(super) async fn library(
        &mut self,
        language: ContentLanguage,
    ) -> Result<ExamLibrary, ExamError> {
        let (remote, offline) = match self.remote_library().await {
            Ok(remote) => (remote, false),
            Err(error) if error.temporarily_unavailable() && self.session.is_registered() => {
                (RemoteLibrary::default(), true)
            }
            Err(error) => return Err(error),
        };
        Ok(ExamLibrary {
            offline,
            saved: present_all(remote.saved, language),
            submitted: present_all(remote.submitted, language),
            downloaded: downloads(&self.account_folder()?, language).await?,
        })
    }

    async fn remote_library(&mut self) -> Result<RemoteLibrary, ExamError> {
        let ids = self.saved().await?.exam_ids;
        let saved = if ids.is_empty() {
            vec![]
        } else {
            let request = self.post(&["exams", "by-ids"])?;
            let answer: Exams = self.call(request.json(&json!({"ids": ids}))).await?;
            answer.exams
        };
        let submitted: Exams = self.call(self.get(&["me", "exams"])?).await?;
        Ok(RemoteLibrary {
            saved,
            submitted: submitted.exams,
        })
    }

    async fn saved(&mut self) -> Result<Saved, ExamError> {
        self.call(self.get(&["me", "saved-exams"])?).await
    }

    /// Whether the person saved `id`; none while the service cannot say.
    pub(super) async fn is_saved(&mut self, id: &str) -> Result<Option<bool>, ExamError> {
        match self.saved().await {
            Ok(saved) => Ok(Some(saved.has(id))),
            Err(error) if error.temporarily_unavailable() => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Saves a material or takes it off the list, and answers whether it is on
    /// it now.
    pub(super) async fn save(&mut self, id: &str, saved: bool) -> Result<bool, ExamError> {
        let request = self.post(&["me", "saved-exams", id])?;
        let answer: Saved = self.call(request.json(&json!({"saved": saved}))).await?;
        Ok(answer.has(id))
    }

    pub(super) async fn remove_download(
        &mut self,
        id: &str,
        language: ContentLanguage,
    ) -> Result<ExamLibrary, ExamError> {
        erase(&self.document_folder(id)?).await?;
        self.library(language).await
    }

    pub(super) async fn delete_submission(
        &mut self,
        id: &str,
        language: ContentLanguage,
    ) -> Result<ExamLibrary, ExamError> {
        let _: Value = self.call(self.post(&["exams", id, "delete"])?).await?;
        erase(&self.document_folder(id)?).await?;
        self.forget_subjects().await?;
        self.library(language).await
    }

    pub(super) async fn report(
        &mut self,
        id: &str,
        reason: ExamReportReason,
        detail: &str,
    ) -> Result<(), ExamError> {
        let report = json!({"reason": reason.api_code(), "detail": detail.trim()});
        let request = self.post(&["exams", id, "report"])?;
        let _: Value = self.call(request.json(&report)).await?;
        Ok(())
    }

    /// Where this device keeps `id` for the session's account.
    pub(super) fn document_folder(&self, id: &str) -> Result<PathBuf, ExamError> {
        Ok(self.share.document_folder(&self.session.account()?.uid, id))
    }
}
