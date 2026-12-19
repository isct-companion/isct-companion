//! Subject lookup from local courses, free search and known subject codes.
use super::remote::{RemoteSubject, SubjectRecords};
use super::*;
use app_rules::text::locale::ContentLanguage;

fn present_subject(
    records: SubjectRecords,
    class_id: Option<u32>,
    language: ContentLanguage,
) -> Result<ExamSubjectPage, ExamError> {
    let web_url = url::Url::parse_with_params(
        &client::site_page("search"),
        [("course", &records.subject.code)],
    )
    .map_err(|_| ExamError::Response)?;
    Ok(records.present(class_id, language, web_url.into()))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SubjectDetails {
    #[serde(flatten)]
    page: SubjectRecords,
    current_teachers: Vec<ExamTeacher>,
    past_teachers: Vec<ExamTeacher>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum SubjectResponse {
    Page(SubjectDetails),
    Moved {
        #[serde(rename = "movedTo")]
        moved_to: Value,
    },
}

#[derive(Deserialize)]
struct Subjects {
    subjects: Vec<RemoteSubject>,
}

impl Subjects {
    fn present(self, language: ContentLanguage) -> Vec<ExamSubject> {
        self.subjects
            .into_iter()
            .map(|subject| subject.present(language))
            .collect()
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum ResolvedSubject {
    Subject(SubjectRecords),
    Candidates(Subjects),
}

impl ResolvedSubject {
    fn present(
        self,
        class_id: Option<u32>,
        language: ContentLanguage,
    ) -> Result<ExamAnswer, ExamError> {
        match self {
            Self::Subject(page) => {
                present_subject(page, class_id, language).map(ExamAnswer::Subject)
            }
            Self::Candidates(hits) => Ok(ExamAnswer::Subjects(hits.present(language))),
        }
    }
}

impl ExamShare {
    pub(super) async fn resolve_course(
        &self,
        session: &mut Session,
        codes: &[String],
        class_id: Option<u32>,
        language: ContentLanguage,
    ) -> Result<ExamAnswer, ExamError> {
        if codes.is_empty() {
            return Ok(ExamAnswer::Subjects(vec![]));
        }
        let mut request = self
            .service(Method::GET, &["subjects", "resolve"])?
            .query(&[("codes", codes.join(","))]);
        if let Some(id) = class_id {
            request = request.query(&[("classId", id)]);
        }
        match self.call::<ResolvedSubject>(session, request).await {
            Ok(resolved) => resolved.present(class_id, language),
            Err(ExamError::SubjectNotFound) => Ok(ExamAnswer::Subjects(vec![])),
            Err(error) => Err(error),
        }
    }

    pub(super) async fn search(
        &self,
        session: &mut Session,
        query: &str,
        language: ContentLanguage,
    ) -> Result<Vec<ExamSubject>, ExamError> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(vec![]);
        }
        let hits: Subjects = self
            .call(
                session,
                self.service(Method::GET, &["subjects", "search"])?
                    .query(&[("q", query), ("limit", "20")]),
            )
            .await?;
        Ok(hits.present(language))
    }

    pub(super) async fn subject(
        &self,
        session: &mut Session,
        code: &str,
        class_id: Option<u32>,
        language: ContentLanguage,
    ) -> Result<ExamSubjectPage, ExamError> {
        let details = self.subject_details(session, code).await?;
        present_subject(details.page, class_id, language)
    }

    async fn subject_details(
        &self,
        session: &mut Session,
        code: &str,
    ) -> Result<SubjectDetails, ExamError> {
        let response: SubjectResponse = self
            .call(
                session,
                self.service(Method::GET, &["subjects", code, "view"])?,
            )
            .await?;
        match response {
            SubjectResponse::Page(details) => Ok(details),
            SubjectResponse::Moved {
                moved_to: Value::String(code),
            } => {
                self.call(
                    session,
                    self.service(Method::GET, &["subjects", &code, "view"])?,
                )
                .await
            }
            SubjectResponse::Moved {
                moved_to: Value::Null,
            } => Err(ExamError::NotFound),
            SubjectResponse::Moved { .. } => Err(ExamError::Response),
        }
    }

    pub(super) async fn upload_subject(
        &self,
        session: &mut Session,
        code: &str,
        language: ContentLanguage,
    ) -> Result<ExamUploadSubject, ExamError> {
        let details = self.subject_details(session, code).await?;
        Ok(ExamUploadSubject {
            removable: false,
            subject: details.page.subject.present(language),
            teachers: form::distinct_teachers(
                details
                    .current_teachers
                    .iter()
                    .chain(&details.past_teachers),
            ),
        })
    }
}

#[cfg(test)]
#[path = "../tests/exam_share__subjects.rs"]
mod tests;
