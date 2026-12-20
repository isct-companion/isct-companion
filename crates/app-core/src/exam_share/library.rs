use super::cache::{
    cache_file, downloads, erase, file_path, local, save_metadata, Cached, TempFile,
};
use super::remote::{present_all, RemoteDocument, RemoteSubject};
use super::*;
use app_rules::text::locale::ContentLanguage;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemoteExam {
    #[serde(flatten)]
    document: RemoteDocument,
    storage_path: String,
    updated_at: u64,
}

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
struct Exams {
    exams: Vec<RemoteDocument>,
}
#[derive(Deserialize)]
struct OneExam {
    exam: Option<RemoteExam>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    exam_ids: Vec<String>,
}
#[derive(Deserialize)]
struct Requests {
    items: Vec<RemoteRequest>,
    cursor: Option<ExamRequestCursor>,
}
#[derive(Deserialize)]
struct ReadUrl {
    url: String,
}

impl ExamShare {
    pub(super) async fn upload_form(
        &self,
        session: &mut Session,
        start: ExamUploadStart,
        language: ContentLanguage,
    ) -> Result<ExamUploadForm, ExamError> {
        let (code, request) = match start {
            ExamUploadStart::Subject { code } => (code, None),
            ExamUploadStart::Request { request } if request.status == "open" => {
                (request.subject.code.clone(), Some(request))
            }
            ExamUploadStart::Request { .. } => return Err(ExamError::InvalidInput),
        };
        let choices = self.choices().await?;
        let subject = self.upload_subject(session, &code, language).await?;
        let first = choices.roles.first().ok_or(ExamError::Unsupported)?.role;
        let provenance = *choices.provenances.first().ok_or(ExamError::Unsupported)?;
        let mut form = ExamUploadForm {
            draft: ExamUploadDraft {
                subject_codes: vec![],
                teacher_ids: request
                    .iter()
                    .flat_map(|item| &item.teachers)
                    .map(|teacher| teacher.id.clone())
                    .collect(),
                new_teachers: vec![],
                all_teachers: false,
                academic_year: request.as_ref().and_then(|item| item.academic_year),
                occasion: request.as_ref().and_then(|item| item.occasion),
                occasion_text: String::new(),
                occasion_number: 0,
                variant: String::new(),
                role: request
                    .as_ref()
                    .and_then(|item| item.wanted_role)
                    .unwrap_or(first),
                role_text: String::new(),
                provenance,
                answer_source: None,
                note: String::new(),
                request_id: request.as_ref().map(|item| item.id.clone()),
            },
            subjects: vec![subject],
            teachers: vec![],
            request,
        };
        form::settle(&mut form, &choices);
        Ok(form)
    }

    pub(super) async fn edit_upload(
        &self,
        session: &mut Session,
        mut form: ExamUploadForm,
        edit: ExamUploadEdit,
        language: ContentLanguage,
    ) -> Result<ExamUploadForm, ExamError> {
        let choices = self.choices().await?;
        match edit {
            ExamUploadEdit::AddSubject { code } => {
                let subject = self.upload_subject(session, &code, language).await?;
                form::add_subject(&mut form, subject, &choices);
            }
            ExamUploadEdit::RemoveSubject { code } => {
                form::remove_subject(&mut form, &code, &choices)?
            }
            ExamUploadEdit::Role { role } => {
                form.draft.role = role;
                form::normalize(&mut form.draft, &choices);
            }
        }
        Ok(form)
    }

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
            .call(
                session,
                self.service(Method::POST, &["exams", id, "delete"])?,
            )
            .await?;
        let uid = session
            .saved
            .as_ref()
            .ok_or(ExamError::SignedOut)?
            .uid
            .clone();
        erase(&self.document_folder(&uid, id)).await?;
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
            .call(
                session,
                self.service(Method::POST, &["requests"])?.json(&draft),
            )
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
            .call(
                session,
                self.service(Method::POST, &["requests", id, "delete"])?,
            )
            .await?;
        self.requests(session, mine, None, language).await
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

    pub(super) async fn open(
        &self,
        session: &mut Session,
        id: &str,
        download: bool,
        language: ContentLanguage,
    ) -> Result<ExamLocalDocument, ExamError> {
        let request = self.service(Method::GET, &["exams", id])?;
        let exam: Result<OneExam, _> = self.call(session, request).await;
        let saved = session.saved.as_ref().ok_or(ExamError::SignedOut)?;
        let registered = saved.registered;
        let base = self.document_folder(&saved.uid, id);
        let cached = cache_file(&base).await?;
        let remote = match exam {
            Ok(OneExam { exam: Some(remote) }) if remote.document.id == id => remote,
            Ok(OneExam { exam: None }) | Err(ExamError::NotFound) => {
                erase(&base).await?;
                return Err(ExamError::NotFound);
            }
            Ok(_) => return Err(ExamError::Response),
            Err(ExamError::Unavailable | ExamError::Network | ExamError::Timeout)
                if cached.is_some() && registered && !download =>
            {
                let cached = cached.ok_or(ExamError::Storage)?;
                return local(&base, cached, true, None, language).await;
            }
            Err(error) => return Err(error),
        };
        let mut metadata;
        if let Some(existing) = cached
            .as_ref()
            .filter(|existing| existing.updated_at == remote.updated_at)
        {
            metadata = Cached {
                document: remote.document.clone(),
                updated_at: existing.updated_at,
                downloaded: existing.downloaded,
                file: existing.file,
            };
            if download && !metadata.downloaded {
                metadata.downloaded = true;
                save_metadata(&base, &metadata).await?;
            }
        } else {
            let url: Result<ReadUrl, _> = self
                .call(
                    session,
                    self.service(Method::POST, &["files", "read-url"])?
                        .json(&json!({"storagePath": remote.storage_path})),
                )
                .await;
            let url = match url {
                Err(ExamError::NotFound) => {
                    erase(&base).await?;
                    return Err(ExamError::NotFound);
                }
                Err(error) if error.temporarily_unavailable() && !download && registered => {
                    return match cached {
                        Some(cached) => local(&base, cached, true, None, language).await,
                        None => Err(error),
                    };
                }
                result => result?,
            };
            let downloaded =
                download || cached.as_ref().is_some_and(|existing| existing.downloaded);
            let file = uuid::Uuid::new_v4();
            metadata = Cached {
                document: remote.document,
                updated_at: remote.updated_at,
                downloaded,
                file,
            };
            let path = file_path(&base, &metadata)?;
            tokio::fs::create_dir_all(&base)
                .await
                .map_err(|_| ExamError::Storage)?;
            let mut keep = TempFile(path.clone());
            // Within the service's own limit for one material, when it names
            // one; reading it offline falls back like the transfer.
            let fetch = async {
                let limit = self.upload_limit().await?.unwrap_or(u64::MAX);
                let url = url::Url::parse(&url.url).map_err(|_| ExamError::Response)?;
                self.api.fetch_file(url, &path, limit).await
            };
            match fetch.await {
                Err(ExamError::NotFound) => {
                    erase(&base).await?;
                    return Err(ExamError::NotFound);
                }
                Err(error) if error.temporarily_unavailable() && !download && registered => {
                    return match cached {
                        Some(cached) => local(&base, cached, true, None, language).await,
                        None => Err(error),
                    };
                }
                result => result?,
            }
            save_metadata(&base, &metadata).await?;
            keep.0.clear();
            let mut entries = tokio::fs::read_dir(&base)
                .await
                .map_err(|_| ExamError::Storage)?;
            while let Some(entry) = entries.next_entry().await.map_err(|_| ExamError::Storage)? {
                if entry.path() != path && entry.file_name() != cache::MANIFEST {
                    let _ = tokio::fs::remove_file(entry.path()).await;
                }
            }
        }
        let saved: Result<Saved, _> = self
            .call(session, self.service(Method::GET, &["me", "saved-exams"])?)
            .await;
        let saved = match saved {
            Ok(answer) => Some(answer.exam_ids.iter().any(|value| value == id)),
            Err(error) if error.temporarily_unavailable() => None,
            Err(error) => return Err(error),
        };
        let _ = self
            .call::<Value>(session, self.service(Method::POST, &["me", "views", id])?)
            .await;
        local(&base, metadata, false, saved, language).await
    }
}
