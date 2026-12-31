//! Subject lookup from local courses, free search and known subject codes.
use super::remote::{RemoteSubject, SubjectRecords};
use super::*;
use app_rules::text::locale::ContentLanguage;
use app_rules::views::search::subject_codes;
use app_rules::workspace::rows;
use serde::Serialize;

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

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct Subjects {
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

/// What the service knows by a course's codes or a subject's own.
#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(super) enum ResolvedSubject {
    Subject(SubjectRecords),
    Candidates(Subjects),
}

impl ResolvedSubject {
    fn none() -> Self {
        Self::Candidates(Subjects { subjects: vec![] })
    }

    pub(super) fn code(&self) -> Option<&str> {
        match self {
            Self::Subject(page) => Some(&page.subject.code),
            Self::Candidates(_) => None,
        }
    }

    pub(super) fn present(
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

enum Lookup {
    Code(String),
    Course(Vec<String>),
}

/// Whose past papers are asked for.
pub(super) struct SubjectQuery {
    lookup: Lookup,
    /// The class whose teachers come first.
    pub(super) class_id: Option<u32>,
    pub(super) freshness: ExamFreshness,
}

impl SubjectQuery {
    pub(super) fn subject(code: String, class_id: Option<u32>) -> Self {
        Self {
            lookup: Lookup::Code(code),
            class_id,
            freshness: ExamFreshness::Recent,
        }
    }

    pub(super) fn course(codes: Vec<String>, class_id: Option<u32>) -> Self {
        Self {
            lookup: Lookup::Course(codes),
            class_id,
            freshness: ExamFreshness::Recent,
        }
    }

    /// Nothing for an action that asks for no subject.
    pub(super) fn of(action: &ExamAction, store: &DataStore) -> Result<Option<Self>, ExamError> {
        let (query, freshness) = match action {
            ExamAction::Subject { code, class_id, freshness } => {
                (Self::subject(code.clone(), *class_id), *freshness)
            }
            ExamAction::CourseSubject { course_id, freshness } => {
                let (codes, class_id) = course_subject(store, course_id)?;
                (Self::course(codes, class_id), *freshness)
            }
            _ => return Ok(None),
        };
        Ok(Some(Self { freshness, ..query }))
    }

    pub(super) fn code_key(code: &str) -> String {
        format!("code:{code}")
    }

    /// The class is part of a course's question: the service resolves by it.
    pub(super) fn key(&self) -> String {
        match &self.lookup {
            Lookup::Code(code) => Self::code_key(code),
            Lookup::Course(codes) => {
                format!("course:{}:{}", codes.join(","), self.class_id.unwrap_or_default())
            }
        }
    }
}

impl ExamShare {
    pub(super) async fn fetch_subject(
        &self,
        session: &mut Session,
        query: &SubjectQuery,
    ) -> Result<ResolvedSubject, ExamError> {
        match &query.lookup {
            Lookup::Code(code) => {
                let details = self.subject_details(session, code).await?;
                Ok(ResolvedSubject::Subject(details.page))
            }
            Lookup::Course(codes) => self.resolve_course(session, codes, query.class_id).await,
        }
    }

    async fn resolve_course(
        &self,
        session: &mut Session,
        codes: &[String],
        class_id: Option<u32>,
    ) -> Result<ResolvedSubject, ExamError> {
        if codes.is_empty() {
            return Ok(ResolvedSubject::none());
        }
        let mut request = self
            .service(Method::GET, &["subjects", "resolve"])?
            .query(&[("codes", codes.join(","))]);
        if let Some(id) = class_id {
            request = request.query(&[("classId", id)]);
        }
        match self.call(session, request).await {
            Err(ExamError::SubjectNotFound) => Ok(ResolvedSubject::none()),
            resolved => resolved,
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

    async fn subject_details(
        &self,
        session: &mut Session,
        code: &str,
    ) -> Result<SubjectDetails, ExamError> {
        let response: SubjectResponse = self
            .call(session, self.service(Method::GET, &["subjects", code, "view"])?)
            .await?;
        match response {
            SubjectResponse::Page(details) => Ok(details),
            SubjectResponse::Moved { moved_to: Value::String(code) } => {
                self.call(session, self.service(Method::GET, &["subjects", &code, "view"])?)
                    .await
            }
            SubjectResponse::Moved { moved_to: Value::Null } => Err(ExamError::NotFound),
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

/// The subject codes and class a local course is looked up by.
pub(super) fn course_subject(
    store: &DataStore,
    course_id: &str,
) -> Result<(Vec<String>, Option<u32>), ExamError> {
    let (workspace, school, _) = store
        .view(&["courses", "lmsCourses"].into())
        .map_err(|_| ExamError::Storage)?;
    let course = rows::by_id(&workspace.courses, course_id).ok_or(ExamError::NotFound)?;
    let codes = subject_codes(&workspace, &school, course);
    let offering = course.offering_id.as_ref();
    let class_id = offering.and_then(|id| id.parse().ok());
    Ok((codes, class_id))
}

#[cfg(test)]
#[path = "../tests/exam_share__subjects.rs"]
mod tests;
