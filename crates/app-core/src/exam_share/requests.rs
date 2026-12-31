//! The board of requests for materials.
use super::remote::RemoteSubject;
use super::*;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemoteRequest {
    #[serde(flatten)]
    request: RequestRecord,
    author_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RequestRecord {
    id: String,
    subject: RemoteSubject,
    teachers: Vec<ExamTeacher>,
    academic_year: Option<u32>,
    occasion: Option<String>,
    wanted_role: Option<String>,
    description: String,
    status: String,
    answer_exam_id: Option<String>,
}

impl RemoteRequest {
    fn model(self, uid: &str, language: ContentLanguage) -> ExamRequest {
        let r = self.request;
        ExamRequest {
            id: r.id,
            subject: r.subject.present(language),
            teachers: r.teachers,
            academic_year: r.academic_year,
            occasion: form::parse_code(r.occasion.as_deref()),
            wanted_role: form::parse_code(r.wanted_role.as_deref()),
            description: r.description,
            status: r.status,
            answer_exam_id: r.answer_exam_id,
            mine: self.author_id == uid,
        }
    }
}

#[derive(Deserialize)]
struct Requests {
    items: Vec<RemoteRequest>,
    cursor: Option<ExamRequestCursor>,
}

impl ExamShare {
    pub(super) async fn requests(
        &self,
        session: &mut Session,
        mine: bool,
        cursor: Option<ExamRequestCursor>,
        language: ContentLanguage,
    ) -> Result<ExamRequestPage, ExamError> {
        let request = if mine {
            self.service(Method::GET, &["me", "requests"])?
        } else {
            self.service(Method::GET, &["requests"])?
        };
        let request = match cursor {
            Some(cursor) => request.query(&[
                ("cursorCreatedAt", cursor.created_at.to_string()),
                ("cursorId", cursor.id),
            ]),
            None => request,
        };
        let answer: Requests = self.call(session, request).await?;
        let uid = &session.saved.as_ref().ok_or(ExamError::SignedOut)?.uid;
        Ok(ExamRequestPage {
            items: answer
                .items
                .into_iter()
                .map(|request| request.model(uid, language))
                .collect(),
            cursor: answer.cursor,
        })
    }

    pub(super) async fn create_request(
        &self,
        session: &mut Session,
        draft: ExamRequestDraft,
    ) -> Result<(), ExamError> {
        let _: Value = self
            .call(session, self.service(Method::POST, &["requests"])?.json(&draft))
            .await?;
        Ok(())
    }

    pub(super) async fn set_request_open(
        &self,
        session: &mut Session,
        id: &str,
        open: bool,
        mine: bool,
        language: ContentLanguage,
    ) -> Result<ExamRequestPage, ExamError> {
        let status = if open { "open" } else { "closed" };
        let _: Value = self
            .call(
                session,
                self.service(Method::POST, &["requests", id, "status"])?
                    .json(&json!({"status": status})),
            )
            .await?;
        self.requests(session, mine, None, language).await
    }

    pub(super) async fn delete_request(
        &self,
        session: &mut Session,
        id: &str,
        mine: bool,
        language: ContentLanguage,
    ) -> Result<ExamRequestPage, ExamError> {
        let _: Value = self
            .call(session, self.service(Method::POST, &["requests", id, "delete"])?)
            .await?;
        self.requests(session, mine, None, language).await
    }
}
