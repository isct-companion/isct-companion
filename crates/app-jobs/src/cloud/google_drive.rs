//! Google Drive for every shell: the `drive.appdata` REST calls and the
//! PKCE authorization that desktop and iOS share. A shell supplies only an
//! access token through [`DriveAuthorization`] (and, for PKCE, the browser).

use super::document::{
    DocumentError, DocumentFuture, ObjectStore, StoredObject, MAX_DOCUMENT_BYTES,
};
use super::CloudProvider;
use app_infra::http::read_response_limited;
#[cfg(any(target_os = "ios", target_os = "macos", target_os = "windows"))]
use app_infra::oauth::code_exchange::Options;
use app_infra::oauth::code_exchange::{self, CodeExchange, OAuthClient};
use app_infra::oauth::OAuthError;
use app_infra::vault::SecretVault;
use app_rules::error::ErrorCode;
use serde::{Deserialize, Serialize};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use url::Url;

/// The vault account every shell keeps the Drive token under.
pub const VAULT_ACCOUNT: &str = "google-drive";
/// The non-sensitive scope for the app's hidden folder; nothing else is asked.
pub const SCOPE: &str = "https://www.googleapis.com/auth/drive.appdata";

/// Supplies a current access token for Drive requests. `refresh` asks for a
/// new one after Drive rejected the last (401).
pub trait DriveAuthorization: Send + Sync {
    fn access_token<'a>(&'a self, refresh: bool) -> DocumentFuture<'a, String>;
    /// Forgets this device's authorization. Nothing is revoked at Google:
    /// revocation ends the grant of every client in the project, so turning
    /// Drive off here would sign the person's other devices out as well.
    fn disconnect(&self) -> Result<(), DocumentError>;
}

fn internal(error: impl ToString) -> DocumentError {
    DocumentError::failed(ErrorCode::Internal, error.to_string())
}

/// This device holds no grant Drive accepts; the person connects it again.
fn signed_out(detail: impl Into<String>) -> DocumentError {
    DocumentError::failed(ErrorCode::DriveSignInRequired, detail)
}

/// Drive answered, but not with what was asked for.
fn refused(what: &str, status: reqwest::StatusCode) -> DocumentError {
    DocumentError::failed(
        ErrorCode::Unavailable,
        format!("Google Drive {what} failed ({}).", status.as_u16()),
    )
}

#[derive(Clone, Debug, Deserialize)]
struct DriveFile {
    id: String,
    etag: String,
}

impl DriveFile {
    /// Both as one object tag; an id has no space.
    fn tag(&self) -> String {
        format!("{} {}", self.id, self.etag)
    }

    fn of_tag(tag: &str) -> Option<Self> {
        let (id, etag) = tag.split_once(' ')?;
        Some(Self { id: id.into(), etag: etag.into() })
    }
}

#[derive(Debug, Deserialize)]
struct DriveFiles {
    #[serde(default)]
    items: Vec<DriveFile>,
    #[serde(rename = "nextPageToken")]
    next: Option<String>,
}

/// The document and the encrypted credential file in Drive's application-data
/// folder.
pub struct GoogleDrive<A> {
    client: reqwest::Client,
    auth: A,
    cached: std::sync::Mutex<Option<StoredObject>>,
}

impl<A: DriveAuthorization> GoogleDrive<A> {
    pub fn new(auth: A) -> Result<Self, DocumentError> {
        let client = app_infra::http::client_builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(45))
            .build()
            .map_err(internal)?;
        Ok(Self {
            client,
            auth,
            cached: Default::default(),
        })
    }

    pub fn authorization(&self) -> &A {
        &self.auth
    }

    async fn send(
        &self,
        method: reqwest::Method,
        url: Url,
        content_type: Option<&str>,
        body: Option<Vec<u8>>,
        etag: Option<&str>,
    ) -> Result<reqwest::Response, DocumentError> {
        if body
            .as_ref()
            .is_some_and(|body| body.len() > MAX_BODY_BYTES)
        {
            return Err(DocumentError::TooLarge);
        }
        // One retry with a fresh token: a native token source (Android) can
        // hand out a token that Drive has already revoked.
        for refresh in [false, true] {
            let mut request = self
                .client
                .request(method.clone(), url.clone())
                .bearer_auth(self.auth.access_token(refresh).await?);
            if let Some(etag) = etag {
                request = request.header(reqwest::header::IF_MATCH, etag);
            }
            if let Some(content_type) = content_type {
                request = request.header(reqwest::header::CONTENT_TYPE, content_type);
            }
            if let Some(body) = &body {
                request = request.body(body.clone());
            }
            let response = request.send().await.map_err(app_infra::http::classify)?;
            if response.status().is_redirection() {
                return Err(refused("request", response.status()));
            }
            if response.status() != reqwest::StatusCode::UNAUTHORIZED {
                return Ok(response);
            }
        }
        Err(signed_out("Google Drive refused the saved authorization."))
    }

    /// Collect every same-name object and the change tag that guards its bytes.
    async fn files_named(&self, name: &str) -> Result<Vec<DriveFile>, DocumentError> {
        let mut base = endpoint("https://www.googleapis.com/drive/v2/files")?;
        base.query_pairs_mut()
            .append_pair("spaces", "appDataFolder")
            .append_pair("q", &format!("title = '{name}' and trashed = false"))
            .append_pair("fields", "nextPageToken,items(id,etag)")
            .append_pair("maxResults", "100");
        let mut files = Vec::new();
        let mut url = base.clone();
        loop {
            let response = self
                .send(reqwest::Method::GET, url, None, None, None)
                .await?;
            if !response.status().is_success() {
                return Err(refused("lookup", response.status()));
            }
            let page: DriveFiles =
                serde_json::from_slice(&read_response_limited(response, 1024 * 1024).await?)
                    .map_err(|error| {
                        DocumentError::failed(ErrorCode::Unavailable, error.to_string())
                    })?;
            files.extend(page.items);
            let Some(next) = page.next else { break };
            url = base.clone();
            url.query_pairs_mut().append_pair("pageToken", &next);
        }
        files.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(files)
    }

    async fn download(&self, id: &str, etag: Option<&str>) -> Result<Vec<u8>, DocumentError> {
        let response = self
            .send(
                reqwest::Method::GET,
                endpoint(&format!("https://www.googleapis.com/drive/v3/files/{id}?alt=media"))?,
                None,
                None,
                etag,
            )
            .await?;
        if response.status() == reqwest::StatusCode::PRECONDITION_FAILED {
            return Err(DocumentError::Conflict);
        }
        if !response.status().is_success() {
            return Err(refused("read", response.status()));
        }
        Ok(read_response_limited(response, MAX_BODY_BYTES).await?)
    }

    /// Reads a file by name; `None` when the folder has none.
    pub(crate) async fn read_file(&self, name: &str) -> Result<Option<Vec<u8>>, DocumentError> {
        match self.files_named(name).await?.first() {
            Some(file) => self.download(&file.id, None).await.map(Some),
            None => Ok(None),
        }
    }

    /// Replaces a file by name, creating it in the app folder if missing.
    pub(crate) async fn write_file(&self, name: &str, bytes: Vec<u8>) -> Result<(), DocumentError> {
        let response = if let Some(file) = self.files_named(name).await?.first() {
            let id = &file.id;
            let mut url =
                endpoint(&format!("https://www.googleapis.com/upload/drive/v3/files/{id}"))?;
            url.query_pairs_mut().append_pair("uploadType", "media");
            self.send(reqwest::Method::PATCH, url, Some("application/json"), Some(bytes), None)
                .await?
        } else {
            return self.create_file(name, bytes).await;
        };
        Self::write_result(response)
    }

    /// Deletes every file of that name. App-folder files skip the trash.
    pub(crate) async fn delete_file(&self, name: &str) -> Result<(), DocumentError> {
        for file in self.files_named(name).await? {
            let id = &file.id;
            let url = endpoint(&format!("https://www.googleapis.com/drive/v3/files/{id}"))?;
            let response = self
                .send(reqwest::Method::DELETE, url, None, None, None)
                .await?;
            if response.status() != reqwest::StatusCode::NOT_FOUND {
                Self::write_result(response)?;
            }
        }
        Ok(())
    }

    async fn create_file(&self, name: &str, bytes: Vec<u8>) -> Result<(), DocumentError> {
        let boundary = format!("isct-companion-{}", code_exchange::random_urlsafe::<18>()?);
        let metadata = serde_json::json!({ "name": name, "parents": ["appDataFolder"] });
        let mut body = format!(
                "--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{metadata}\r\n--{boundary}\r\nContent-Type: application/octet-stream\r\n\r\n"
            )
            .into_bytes();
        body.extend_from_slice(&bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let mut url = endpoint("https://www.googleapis.com/upload/drive/v3/files")?;
        url.query_pairs_mut().append_pair("uploadType", "multipart");
        let response = self
            .send(
                reqwest::Method::POST,
                url,
                Some(&format!("multipart/related; boundary={boundary}")),
                Some(body),
                None,
            )
            .await?;
        Self::write_result(response)
    }

    fn write_result(response: reqwest::Response) -> Result<(), DocumentError> {
        if !response.status().is_success() {
            return Err(refused("write", response.status()));
        }
        Ok(())
    }

    /// Drive names are not unique: two devices syncing for the first time can
    /// create a file each. Both are read, until a write leaves one.
    async fn read_objects(&self, name: &str) -> Result<Vec<StoredObject>, DocumentError> {
        let mut objects = Vec::new();
        for file in self.files_named(name).await? {
            objects.push(self.read_object(name, &file).await?);
        }
        Ok(objects)
    }

    /// Only reuse the current document, after an authenticated listing confirms its tag.
    async fn read_object(
        &self,
        name: &str,
        file: &DriveFile,
    ) -> Result<StoredObject, DocumentError> {
        let tag = file.tag();
        let cacheable = name == super::document::CLOUD_FILE_NAME && !file.etag.is_empty();
        if cacheable {
            let held = self.cached.lock().map_err(internal)?;
            if let Some(object) = held.as_ref().filter(|held| held.tag == tag) {
                return Ok(object.clone());
            }
        }
        let bytes = self
            .download(&file.id, cacheable.then_some(file.etag.as_str()))
            .await?;
        let object = StoredObject { bytes, tag };
        if cacheable && object.bytes.len() <= 512 * 1024 {
            *self.cached.lock().map_err(internal)? = Some(object.clone());
        }
        Ok(object)
    }

    async fn write_object(
        &self,
        name: &str,
        bytes: Vec<u8>,
        replaces: &[String],
    ) -> Result<(), DocumentError> {
        let replaced: Option<Vec<_>> = replaces.iter().map(|tag| DriveFile::of_tag(tag)).collect();
        let replaced = replaced.ok_or(DocumentError::Conflict)?;
        let Some((primary, duplicates)) = replaced.split_first() else {
            // A concurrent first upload creates a sibling for the next merge.
            return self.create_file(name, bytes).await;
        };
        let id = &primary.id;
        let response = self
            .send(
                reqwest::Method::PUT,
                endpoint(&format!(
                    "https://www.googleapis.com/upload/drive/v2/files/{id}?uploadType=media"
                ))?,
                Some("application/octet-stream"),
                Some(bytes),
                Some(&primary.etag),
            )
            .await?;
        if matches!(
            response.status(),
            reqwest::StatusCode::PRECONDITION_FAILED | reqwest::StatusCode::NOT_FOUND
        ) {
            log::warn!("Google Drive rejected conditional write");
            return Err(DocumentError::Conflict);
        }
        Self::write_result(response)?;
        self.delete_merged_duplicates(duplicates).await;
        Ok(())
    }

    /// A racing edit keeps its own file for the next reconciliation.
    async fn delete_merged_duplicates(&self, duplicates: &[DriveFile]) {
        for file in duplicates {
            let id = &file.id;
            let deleted = match endpoint(&format!("https://www.googleapis.com/drive/v2/files/{id}"))
            {
                Ok(url) => self
                    .send(reqwest::Method::DELETE, url, None, None, Some(&file.etag))
                    .await
                    .is_ok_and(|response| response.status().is_success()),
                Err(_) => false,
            };
            if !deleted {
                app_infra::diagnostics::info(
                    "cloud-sync",
                    "A duplicate Drive file stays until the next merge",
                );
            }
        }
    }
}

const MAX_BODY_BYTES: usize = MAX_DOCUMENT_BYTES;

fn endpoint(raw: &str) -> Result<Url, DocumentError> {
    Url::parse(raw).map_err(internal)
}

fn only_drive(provider: CloudProvider) -> Result<(), DocumentError> {
    if provider == CloudProvider::GoogleDrive {
        Ok(())
    } else {
        Err(DocumentError::failed(
            ErrorCode::Unavailable,
            "This store only serves Google Drive.",
        ))
    }
}

impl<A: DriveAuthorization> ObjectStore for GoogleDrive<A> {
    fn read<'a>(
        &'a self,
        provider: CloudProvider,
        name: &'a str,
    ) -> DocumentFuture<'a, Vec<StoredObject>> {
        Box::pin(async move {
            only_drive(provider)?;
            self.read_objects(name).await
        })
    }

    fn write<'a>(
        &'a self,
        provider: CloudProvider,
        name: &'a str,
        bytes: Vec<u8>,
        replaces: Vec<String>,
    ) -> DocumentFuture<'a, ()> {
        Box::pin(async move {
            only_drive(provider)?;
            self.write_object(name, bytes, &replaces).await
        })
    }

    fn disconnect(&self, provider: CloudProvider) -> Result<(), DocumentError> {
        only_drive(provider)?;
        *self.cached.lock().map_err(internal)? = None;
        self.auth.disconnect()
    }
}

#[derive(Debug, Deserialize, Serialize)]
struct StoredToken {
    access_token: String,
    refresh_token: Option<String>,
    expires_at: u64,
    client_id: String,
}

/// The Drive grant uses the same vault account and document on every PKCE host.
pub struct Pkce<V> {
    exchange: CodeExchange,
    vault: V,
    oauth: OAuthClient,
    #[cfg(target_os = "ios")]
    interactive: tokio::sync::Mutex<()>,
}

impl<V: SecretVault> Pkce<V> {
    pub fn new(vault: V, oauth: OAuthClient) -> Result<Self, DocumentError> {
        Ok(Self {
            exchange: CodeExchange::new()?,
            vault,
            oauth,
            #[cfg(target_os = "ios")]
            interactive: tokio::sync::Mutex::new(()),
        })
    }

    pub fn vault(&self) -> &V {
        &self.vault
    }

    #[cfg(target_os = "ios")]
    pub async fn connect(
        &self,
        browser: &dyn app_infra::oauth::NativeBrowserAuth,
        cancel: &tokio_util::sync::CancellationToken,
    ) -> Result<(), super::CloudSyncError> {
        let _interactive = self.interactive.try_lock().map_err(|_| OAuthError::Busy)?;
        let (pending, callback) =
            app_infra::oauth::authorize(&self.oauth, DRIVE_OPTIONS, browser, cancel).await?;
        let result = tokio::select! {
            biased;
            _ = cancel.cancelled() => Err(OAuthError::Cancelled),
            result = self.exchange.exchange(&self.oauth, &pending, &callback) => result,
        };
        self.save_grant(&self.oauth.id, result?)
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub async fn connect(
        &self,
        override_id: Option<&str>,
        browser: &dyn app_infra::oauth::NativeBrowserAuth,
        cancel: &tokio_util::sync::CancellationToken,
    ) -> Result<(), super::CloudSyncError> {
        let client_id = override_id.unwrap_or(&self.oauth.id);
        let (pending, callback) =
            app_infra::oauth::authorize(client_id, 42813, DRIVE_OPTIONS, browser, cancel).await?;
        let token = tokio::select! {
            biased;
            _ = cancel.cancelled() => Err(OAuthError::Cancelled),
            result = self.exchange.exchange(&self.oauth, &pending, &callback) => result,
        }?;
        self.save_grant(client_id, token)
    }

    #[cfg(any(target_os = "ios", target_os = "macos", target_os = "windows"))]
    fn save_grant(
        &self,
        client_id: &str,
        token: code_exchange::Tokens,
    ) -> Result<(), super::CloudSyncError> {
        Ok(self.save(&StoredToken {
            access_token: token.access_token,
            refresh_token: token.refresh_token,
            expires_at: expires_at(token.expires_in),
            client_id: client_id.into(),
        })?)
    }

    /// Whether the vault holds a usable saved authorization.
    pub fn authorized(&self) -> Result<bool, DocumentError> {
        Ok(self.stored()?.is_some_and(|token| {
            !token.access_token.is_empty() && code_exchange::valid_client_id(&token.client_id)
        }))
    }

    fn stored(&self) -> Result<Option<StoredToken>, DocumentError> {
        let Some(raw) = self.vault.load(VAULT_ACCOUNT)? else {
            return Ok(None);
        };
        Ok(serde_json::from_str(&raw).ok())
    }

    fn save(&self, token: &StoredToken) -> Result<(), DocumentError> {
        let raw = serde_json::to_string(token).map_err(internal)?;
        Ok(self.vault.store(VAULT_ACCOUNT, &raw)?)
    }
}

impl<V: SecretVault> DriveAuthorization for Pkce<V> {
    fn access_token<'a>(&'a self, refresh: bool) -> DocumentFuture<'a, String> {
        Box::pin(async move {
            let mut token = self
                .stored()?
                .filter(|token| {
                    !token.access_token.is_empty()
                        && code_exchange::valid_client_id(&token.client_id)
                })
                .ok_or_else(|| signed_out("No Google Drive authorization is saved."))?;
            if !refresh && token.expires_at > now() {
                return Ok(token.access_token);
            }
            let refresh_token = token
                .refresh_token
                .clone()
                .ok_or_else(|| signed_out("The saved authorization expired."))?;
            let refreshed = self
                .exchange
                .refresh(&self.oauth, &token.client_id, &refresh_token)
                .await
                .map_err(|error| match error {
                    // Google revoked the grant, or the client it was made
                    // with is no longer configured.
                    OAuthError::Rejected { status: 400..=499, .. } => signed_out(format!(
                        "{error} The grant belongs to OAuth client {}.",
                        token.client_id
                    )),
                    error => error.into(),
                })?;
            token.access_token = refreshed.access_token;
            if let Some(value) = refreshed.refresh_token {
                token.refresh_token = Some(value);
            }
            token.expires_at = expires_at(refreshed.expires_in);
            self.save(&token)?;
            Ok(token.access_token)
        })
    }

    fn disconnect(&self) -> Result<(), DocumentError> {
        Ok(self.vault.delete(VAULT_ACCOUNT)?)
    }
}

#[cfg(any(target_os = "ios", target_os = "macos", target_os = "windows"))]
const DRIVE_OPTIONS: Options<'static> = Options {
    scope: SCOPE,
    prompt: "consent",
    offline: true,
    hosted_domain: None,
    nonce: None,
};

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn expires_at(seconds: Option<u64>) -> u64 {
    let seconds = seconds
        .filter(|seconds| (60..=2_592_000).contains(seconds))
        .unwrap_or(3_600);
    now() + seconds.saturating_sub(60)
}

#[cfg(test)]
#[path = "../tests/jobs__cloud__google_drive.rs"]
mod tests;
