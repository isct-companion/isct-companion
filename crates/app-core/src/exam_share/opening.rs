//! Opening one material: from the service, or the copy kept here.
use super::cache::{cache_file, erase, file_path, local, save_metadata, Cached, TempFile};
use super::library::Saved;
use super::remote::RemoteDocument;
use super::*;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemoteExam {
    #[serde(flatten)]
    document: RemoteDocument,
    storage_path: String,
    updated_at: u64,
}

#[derive(Deserialize)]
struct OneExam {
    exam: Option<RemoteExam>,
}

#[derive(Deserialize)]
struct ReadUrl {
    url: String,
}

impl ExamShare {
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
