//! Opening one material: from the service, or the copy kept here.
use super::cache::{
    cache_file, erase, file_path, local, save_metadata, Cached, TempFile, MANIFEST,
};
use super::remote::RemoteDocument;
use super::*;
use std::path::Path;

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
    /// Null once the service has removed it. An answer without the field is no
    /// answer about the exam, so it must not erase the copy kept here.
    #[serde(deserialize_with = "Option::deserialize")]
    exam: Option<RemoteExam>,
}

#[derive(Deserialize)]
struct ReadUrl {
    url: String,
}

impl Turn<'_> {
    /// Opens a material, and keeps it past its preview with `download`. While
    /// the service cannot be reached, the copy kept here stands in, unless the
    /// person asked to download it.
    pub(super) async fn open(
        &mut self,
        id: &str,
        download: bool,
        language: ContentLanguage,
    ) -> Result<ExamLocalDocument, ExamError> {
        let exam = self.read_exam(id).await;
        let folder = self.document_folder(id)?;
        let registered = self.session.is_registered();
        let kept = cache_file(&folder).await?;

        let current = match exam {
            Ok(exam) => {
                self.keep_current(&folder, exam, kept.as_ref(), download)
                    .await
            }
            Err(error) => Err(error),
        };
        let current = match current {
            Ok(current) => current,
            // The service no longer has it, so it goes here too.
            Err(ExamError::NotFound) => {
                erase(&folder).await?;
                return Err(ExamError::NotFound);
            }
            Err(error) if error.temporarily_unavailable() && registered && !download => {
                let kept = kept.ok_or(error)?;
                return local(&folder, kept, true, None, language).await;
            }
            Err(error) => return Err(error),
        };

        let saved = self.is_saved(id).await?;
        // A view the service did not hear of changes nothing here.
        let viewed = self.post(&["me", "views", id])?;
        let _ = self.call::<Value>(viewed).await;
        local(&folder, current, false, saved, language).await
    }

    async fn read_exam(&mut self, id: &str) -> Result<RemoteExam, ExamError> {
        let answer: OneExam = self.call(self.get(&["exams", id])?).await?;
        let exam = answer.exam.ok_or(ExamError::NotFound)?;
        if exam.document.id != id {
            return Err(ExamError::Response);
        }
        Ok(exam)
    }

    /// Keeps `exam` as the service has it now: its file is read only when the
    /// one kept here is of another version.
    async fn keep_current(
        &mut self,
        folder: &Path,
        exam: RemoteExam,
        kept: Option<&Cached>,
        download: bool,
    ) -> Result<Cached, ExamError> {
        let downloaded = download || kept.is_some_and(|kept| kept.downloaded);
        if let Some(kept) = kept.filter(|kept| kept.updated_at == exam.updated_at) {
            let current = Cached {
                document: exam.document,
                updated_at: exam.updated_at,
                downloaded,
                file: kept.file,
            };
            if downloaded != kept.downloaded {
                save_metadata(folder, &current).await?;
            }
            return Ok(current);
        }

        let request = self.post(&["files", "read-url"])?;
        let request = request.json(&json!({"storagePath": exam.storage_path}));
        let file: ReadUrl = self.call(request).await?;
        let current = Cached {
            document: exam.document,
            updated_at: exam.updated_at,
            downloaded,
            file: uuid::Uuid::new_v4(),
        };
        self.share.fetch(folder, &current, &file.url).await?;
        Ok(current)
    }
}

impl ExamShare {
    /// Reads the file of `current` at `url` into `folder`, where it replaces
    /// the version before it.
    async fn fetch(&self, folder: &Path, current: &Cached, url: &str) -> Result<(), ExamError> {
        let path = file_path(folder, current)?;
        tokio::fs::create_dir_all(folder)
            .await
            .map_err(|_| ExamError::Storage)?;
        let file = TempFile(path.clone());
        // Within the service's own limit for one material, when it names one;
        // reading it offline falls back like the transfer.
        let limit = self.upload_limit().await?.unwrap_or(u64::MAX);
        let url = url::Url::parse(url).map_err(|_| ExamError::Response)?;
        self.api.fetch_file(url, &path, limit).await?;
        save_metadata(folder, current).await?;
        file.keep();
        remove_other_files(folder, &path).await
    }
}

/// Leaves the file at `path` and its record alone in `folder`.
async fn remove_other_files(folder: &Path, path: &Path) -> Result<(), ExamError> {
    let mut entries = tokio::fs::read_dir(folder)
        .await
        .map_err(|_| ExamError::Storage)?;
    while let Some(entry) = entries.next_entry().await.map_err(|_| ExamError::Storage)? {
        if entry.path() != path && entry.file_name() != MANIFEST {
            let _ = tokio::fs::remove_file(entry.path()).await;
        }
    }
    Ok(())
}
