//! Sending a material: what the service checks before the file goes out, the
//! file itself, its registration, and what a run that ended early left.
use super::upload_file::Prepared;
use super::upload_journal::{Journal, Pending, Phase, Registration};
use super::upload_status::{mode, progress};
use super::*;
use app_infra::clock;
use bytes::Bytes;
use reqwest::{header, Body};
use serde::Serialize;

const REGISTER_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AuthorizationRequest<'a> {
    #[serde(flatten)]
    fields: &'a ExamUploadDraft,
    file_name: &'a str,
    content_type: &'a str,
    size: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Authorization {
    storage_path: String,
    upload_url: String,
    content_type: String,
}

/// Where the service takes the file, once its answer was checked.
struct Destination {
    url: url::Url,
    storage_path: String,
}

#[derive(Deserialize)]
struct Duplicate {
    exists: bool,
}

#[derive(Deserialize)]
struct Deleted {
    deleted: bool,
}

impl Turn<'_> {
    /// Shows whether the account now in the session left an upload to recover.
    pub(super) fn settle_upload(&self) {
        let pending = upload_journal::pending_upload(&self.share.folder, &self.session);
        self.share.upload.settled(pending);
    }

    pub(super) async fn upload(
        &mut self,
        files: Vec<ExamUploadFile>,
        draft: ExamUploadDraft,
    ) -> Result<ExamAnswer, ExamError> {
        let uid = self.upload_account().await?;
        let journal = self.share.upload_journal(&uid);
        if journal.read().await?.is_some() {
            return Err(ExamError::UploadPending);
        }

        let tracker = &self.share.upload;
        let _run = tracker.begin(&journal, ExamUploadPhase::Preparing, self.cancel);
        self.send_upload(&uid, &journal, files, draft).await
    }

    /// Finishes or cleans up what an earlier run left.
    pub(super) async fn recover_upload(&mut self) -> Result<ExamAnswer, ExamError> {
        let uid = self.upload_account().await?;
        let journal = self.share.upload_journal(&uid);
        let tracker = &self.share.upload;
        let Some(pending) = journal.read().await? else {
            tracker.settled(false);
            return Ok(ExamAnswer::Done);
        };
        if pending.is_held_back() {
            return Err(ExamError::UploadPending);
        }

        match pending.phase {
            Phase::Register => {
                let _run = tracker.begin(&journal, ExamUploadPhase::Registering, self.cancel);
                self.register_upload(&journal, pending).await
            }
            Phase::Transfer | Phase::Cleanup => {
                let _run = tracker.begin(&journal, ExamUploadPhase::Cleaning, self.cancel);
                self.roll_back_upload(&journal, pending).await?;
                Ok(ExamAnswer::Done)
            }
        }
    }

    /// The uid of the connected account, which is resumed if needed.
    async fn upload_account(&mut self) -> Result<String, ExamError> {
        if self.session.token.is_none() {
            interrupt(self.cancel, self.resume()).await?;
        }
        if !matches!(self.session.status, ExamAccountStatus::Connected) {
            return Err(ExamError::Consent);
        }
        Ok(self.session.account()?.uid.clone())
    }

    async fn send_upload(
        &mut self,
        uid: &str,
        journal: &Journal,
        files: Vec<ExamUploadFile>,
        mut draft: ExamUploadDraft,
    ) -> Result<ExamAnswer, ExamError> {
        let choices = interrupt(self.cancel, self.share.choices()).await?;
        form::normalize(&mut draft, &choices);
        let file = self.prepare_file(files, &choices.limits).await?;
        self.check_not_known(&file).await?;
        let destination = self.authorize(uid, &draft, &file).await?;

        // Kept before the file goes out, so whatever ends this run leaves
        // what a recovery needs.
        let size = file.size();
        let mut pending = Pending::transfer(Registration {
            fields: draft,
            storage_path: destination.storage_path,
            file_name: file.name,
            file_size: size,
            file_type: file.content_type.into(),
            file_hash: file.hash,
        });
        journal.write(&pending).await?;

        let transfer = self
            .share
            .put(destination.url, file.content_type, file.bytes, size);
        if let Err(error) = interrupt(self.cancel, transfer).await {
            pending.hold_back();
            journal.write(&pending).await?;
            return Err(error);
        }
        self.register_upload(journal, pending).await
    }

    async fn prepare_file(
        &self,
        files: Vec<ExamUploadFile>,
        limits: &ExamLimits,
    ) -> Result<Prepared, ExamError> {
        // A service that names no limit checks the size itself.
        let limit = limits.max_upload_bytes.map_or(u64::MAX, u64::from);
        let cancel = self.cancel.clone();
        tokio::task::spawn_blocking(move || upload_file::prepare(&files, limit, &cancel))
            .await
            .map_err(|_| ExamError::UploadFile)?
    }

    async fn check_not_known(&mut self, file: &Prepared) -> Result<(), ExamError> {
        let request = self.post(&["exams", "hash-exists"])?;
        let request = request.json(&json!({ "fileHash": file.hash }));
        let answer: Duplicate = interrupt(self.cancel, self.call(request)).await?;
        if answer.exists {
            return Err(ExamError::UploadDuplicate);
        }
        Ok(())
    }

    /// Asks where the file goes. The whole draft goes with the request, so the
    /// service can refuse it before the file is sent.
    async fn authorize(
        &mut self,
        uid: &str,
        draft: &ExamUploadDraft,
        file: &Prepared,
    ) -> Result<Destination, ExamError> {
        let request = self.post(&["exams", "uploads", "authorize"])?;
        let request = request.json(&service_body(&AuthorizationRequest {
            fields: draft,
            file_name: &file.name,
            content_type: file.content_type,
            size: file.size(),
        })?);
        let answer: Authorization = interrupt(self.cancel, self.call(request)).await?;

        // The file goes to the service's storage and to the person's own place
        // there, whatever the answer says.
        let url = url::Url::parse(&answer.upload_url).map_err(|_| ExamError::Response)?;
        let path: Vec<_> = answer.storage_path.split('/').collect();
        let own_place = matches!(path.as_slice(),
            ["exams", owner, key] if *owner == uid && !matches!(*key, "" | "." | ".."));
        if !client::is_file_url(&url) || answer.content_type != file.content_type || !own_place {
            return Err(ExamError::Response);
        }
        Ok(Destination {
            url,
            storage_path: answer.storage_path,
        })
    }

    /// Has the service publish the file at the storage.
    async fn register_upload(
        &mut self,
        journal: &Journal,
        mut pending: Pending,
    ) -> Result<ExamAnswer, ExamError> {
        self.share.upload.update(mode(ExamUploadPhase::Registering));
        pending.phase = Phase::Register;
        pending.hold_back();
        journal.write(&pending).await?;

        let request = self.post(&["exams"])?.timeout(REGISTER_TIMEOUT);
        let request = request.json(&service_body(&pending.registration)?);
        let answer: Result<Value, _> = interrupt(self.cancel, self.call(request)).await;
        let exam_id = match answer {
            // Registered by this attempt, or by one whose answer was lost. An
            // answer without a readable id is a success all the same.
            Ok(created) => created["examId"].as_str().map(str::to_owned),
            Err(ExamError::UploadRegistered) => None,
            // Refused: the file it left is removed.
            Err(error) if error.refused_by_service() => {
                pending.phase = Phase::Cleanup;
                pending.retry_after = clock::now().timestamp();
                journal.write(&pending).await?;
                let _ = self.roll_back_upload(journal, pending).await;
                return Err(error);
            }
            // The answer may have been lost: recover it later.
            Err(
                ExamError::Network
                | ExamError::Timeout
                | ExamError::Response
                | ExamError::Unavailable,
            ) => {
                pending.hold_back();
                journal.write(&pending).await?;
                return Err(ExamError::UploadPending);
            }
            // The session ended or the run stopped; recovery resumes it.
            Err(error) => return Err(error),
        };

        self.forget_subjects().await?;
        journal.remove().await?;
        Ok(ExamAnswer::Uploaded(exam_id))
    }

    /// Has the service remove the file no material refers to.
    async fn roll_back_upload(
        &mut self,
        journal: &Journal,
        mut pending: Pending,
    ) -> Result<(), ExamError> {
        self.share.upload.update(mode(ExamUploadPhase::Cleaning));
        let request = self.post(&["exams", "uploads", "rollback"])?;
        let storage_path = &pending.registration.storage_path;
        let request = request.json(&json!({ "storagePath": storage_path }));
        let answer: Result<Deleted, _> = interrupt(self.cancel, self.call(request)).await;
        match answer {
            Ok(Deleted { deleted: true }) => journal.remove().await,
            Ok(Deleted { deleted: false }) => Err(ExamError::UploadPending),
            // A material refers to it after all, so it was registered.
            Err(ExamError::UploadInUse) => {
                pending.phase = Phase::Register;
                journal.write(&pending).await?;
                Err(ExamError::UploadPending)
            }
            Err(error) => Err(error),
        }
    }
}

impl ExamShare {
    async fn put(
        &self,
        url: url::Url,
        content_type: &str,
        bytes: Vec<u8>,
        total: u32,
    ) -> Result<(), ExamError> {
        self.upload
            .update(progress(ExamUploadPhase::Transferring, 0, total));
        // The body can outlive this request future. A channel reports bytes consumed
        // by the HTTP transport without borrowing application state in the stream.
        let (report, mut received) = tokio::sync::watch::channel(0);
        let chunks = futures_util::stream::unfold(
            (Bytes::from(bytes), 0, report),
            |(mut rest, sent, report)| async move {
                if rest.is_empty() {
                    return None;
                }
                let chunk = rest.split_to(rest.len().min(64 * 1024));
                let sent = sent + chunk.len() as u32;
                report.send_replace(sent);
                Some((Ok::<_, std::io::Error>(chunk), (rest, sent, report)))
            },
        );
        let request = self
            .api
            .put_file(url)
            .header(header::CONTENT_TYPE, content_type)
            .header(header::CONTENT_LENGTH, total)
            .header(header::IF_NONE_MATCH, "*")
            .body(Body::wrap_stream(chunks))
            .send();
        tokio::pin!(request);
        let response = loop {
            tokio::select! {
                response = &mut request => break response.map_err(client::network)?,
                Ok(()) = received.changed() => {
                    let sent = *received.borrow_and_update();
                    self.upload.update(progress(ExamUploadPhase::Transferring, sent, total));
                }
            }
        };
        if !response.status().is_success() {
            return Err(ExamError::Unavailable);
        }
        Ok(())
    }
}

/// `value` as the service reads it: an occasion not picked yet is left out,
/// which the service refuses, rather than sent as null, which it still takes
/// as 1.4.0's "unknown" occasion.
pub(super) fn service_body(value: &impl Serialize) -> Result<Value, ExamError> {
    let mut body = serde_json::to_value(value).map_err(|_| ExamError::Response)?;
    if let Some(fields) = body.as_object_mut() {
        if fields.get("occasion").is_some_and(Value::is_null) {
            fields.remove("occasion");
        }
    }
    Ok(body)
}
