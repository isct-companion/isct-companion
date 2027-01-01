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
    fn present(self, uid: &str, language: ContentLanguage) -> ExamRequest {
        let record = self.request;
        ExamRequest {
            id: record.id,
            subject: record.subject.present(language),
            teachers: record.teachers,
            academic_year: record.academic_year,
            occasion: form::parse_code(record.occasion.as_deref()),
            wanted_role: form::parse_code(record.wanted_role.as_deref()),
            description: record.description,
            status: record.status,
            answer_exam_id: record.answer_exam_id,
            mine: self.author_id == uid,
        }
    }
}

#[derive(Deserialize)]
struct Requests {
    items: Vec<RemoteRequest>,
    cursor: Option<ExamRequestCursor>,
}

impl Turn<'_> {
    pub(super) async fn requests(
        &mut self,
        mine: bool,
        cursor: Option<ExamRequestCursor>,
        language: ContentLanguage,
    ) -> Result<ExamRequestPage, ExamError> {
        let board: &[&str] = if mine {
            &["me", "requests"]
        } else {
            &["requests"]
        };
        let mut request = self.get(board)?;
        if let Some(cursor) = cursor {
            request = request.query(&[
                ("cursorCreatedAt", cursor.created_at.to_string()),
                ("cursorId", cursor.id),
            ]);
        }
        let answer: Requests = self.call(request).await?;

        let uid = &self.session.account()?.uid;
        let items = answer.items.into_iter();
        Ok(ExamRequestPage {
            items: items.map(|item| item.present(uid, language)).collect(),
            cursor: answer.cursor,
        })
    }

    pub(super) async fn create_request(
        &mut self,
        draft: ExamRequestDraft,
    ) -> Result<(), ExamError> {
        let _: Value = self.call(self.post(&["requests"])?.json(&draft)).await?;
        Ok(())
    }

    pub(super) async fn set_request_open(
        &mut self,
        id: &str,
        open: bool,
        mine: bool,
        language: ContentLanguage,
    ) -> Result<ExamRequestPage, ExamError> {
        let status = if open { "open" } else { "closed" };
        let request = self.post(&["requests", id, "status"])?;
        let _: Value = self.call(request.json(&json!({"status": status}))).await?;
        self.requests(mine, None, language).await
    }

    pub(super) async fn delete_request(
        &mut self,
        id: &str,
        mine: bool,
        language: ContentLanguage,
    ) -> Result<ExamRequestPage, ExamError> {
        let _: Value = self.call(self.post(&["requests", id, "delete"])?).await?;
        self.requests(mine, None, language).await
    }
}
