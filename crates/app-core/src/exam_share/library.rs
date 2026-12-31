use super::cache::{downloads, erase};
use super::remote::{present_all, RemoteDocument};
use super::*;

#[derive(Deserialize)]
struct Exams {
    exams: Vec<RemoteDocument>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Saved {
    pub(super) exam_ids: Vec<String>,
}

impl ExamShare {
    pub(super) async fn remove_download(
        &self,
        session: &mut Session,
        id: &str,
        language: ContentLanguage,
    ) -> Result<ExamLibrary, ExamError> {
        let uid = session
            .saved
            .as_ref()
            .ok_or(ExamError::SignedOut)?
            .uid
            .clone();
        erase(&self.document_folder(&uid, id)).await?;
        self.library(session, language).await
    }

    pub(super) async fn save(
        &self,
        session: &mut Session,
        id: &str,
        saved: bool,
    ) -> Result<bool, ExamError> {
        let answer: Saved = self
            .call(
                session,
                self.service(Method::POST, &["me", "saved-exams", id])?
                    .json(&json!({"saved": saved})),
            )
            .await?;
        Ok(answer.exam_ids.iter().any(|saved| saved == id))
    }

    pub(super) async fn delete_submission(
        &self,
        session: &mut Session,
        id: &str,
        language: ContentLanguage,
    ) -> Result<ExamLibrary, ExamError> {
        let _: Value = self
            .call(session, self.service(Method::POST, &["exams", id, "delete"])?)
            .await?;
        let uid = session
            .saved
            .as_ref()
            .ok_or(ExamError::SignedOut)?
            .uid
            .clone();
        erase(&self.document_folder(&uid, id)).await?;
        self.forget_subjects(session).await?;
        self.library(session, language).await
    }

    pub(super) async fn report(
        &self,
        session: &mut Session,
        id: &str,
        reason: ExamReportReason,
        detail: &str,
    ) -> Result<(), ExamError> {
        let detail = detail.trim();
        let _: Value = self
            .call(
                session,
                self.service(Method::POST, &["exams", id, "report"])?
                    .json(&json!({"reason": reason.api_code(), "detail": detail})),
            )
            .await?;
        Ok(())
    }

    pub(super) async fn library(
        &self,
        session: &mut Session,
        language: ContentLanguage,
    ) -> Result<ExamLibrary, ExamError> {
        let remote = self.remote_library(session).await;
        let (saved, submitted, offline) = match remote {
            Ok((saved, submitted)) => (saved, submitted, false),
            Err(error)
                if error.temporarily_unavailable()
                    && session
                        .saved
                        .as_ref()
                        .is_some_and(|session| session.registered) =>
            {
                (vec![], vec![], true)
            }
            Err(error) => return Err(error),
        };
        let uid = &session.saved.as_ref().ok_or(ExamError::SignedOut)?.uid;
        Ok(ExamLibrary {
            offline,
            saved: present_all(saved, language),
            submitted: present_all(submitted, language),
            downloaded: downloads(&self.account_folder(uid), language).await?,
        })
    }

    async fn remote_library(
        &self,
        session: &mut Session,
    ) -> Result<(Vec<RemoteDocument>, Vec<RemoteDocument>), ExamError> {
        let saved: Saved = self
            .call(session, self.service(Method::GET, &["me", "saved-exams"])?)
            .await?;
        let exams = if saved.exam_ids.is_empty() {
            vec![]
        } else {
            let answer: Exams = self
                .call(
                    session,
                    self.service(Method::POST, &["exams", "by-ids"])?
                        .json(&json!({"ids": saved.exam_ids})),
                )
                .await?;
            answer.exams
        };
        let submitted: Exams = self
            .call(session, self.service(Method::GET, &["me", "exams"])?)
            .await?;
        Ok((exams, submitted.exams))
    }
}
