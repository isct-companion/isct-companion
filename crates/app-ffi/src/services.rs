//! Service adapters share the session's Core, operation scope and platform ports.
#[cfg(not(feature = "ocr"))]
use crate::session::unavailable;
use crate::{
    json::{project, project_input},
    types::*,
    JsonValue, Operation, OperationResult, SdkError, Session,
};
use std::sync::Arc;
fn note_error(e: app_core::notes::NoteError) -> SdkError {
    crate::error::coded(&e)
}
fn material_error(e: app_core::course_materials::MaterialError) -> SdkError {
    crate::error::coded(&e)
}
#[uniffi::export]
impl Session {
    pub fn save_note(
        &self,
        context: CourseFolder,
        id: String,
        text: String,
    ) -> Result<Arc<Operation>, SdkError> {
        self.blocking(move |i| {
            let notes = i.core.runtime.notes.at(i.files.clone());
            Ok(OperationResult::File {
                file: project(
                    notes
                        .save(&i.core.store, project_input(context)?, id, text)
                        .map_err(note_error)?,
                )?,
            })
        })
    }
    pub fn read_note(&self, context: CourseFolder, id: String) -> Result<Arc<Operation>, SdkError> {
        self.blocking(move |i| {
            Ok(OperationResult::File {
                file: project(
                    i.core
                        .runtime
                        .notes
                        .at(i.files.clone())
                        .read(&i.core.store, project_input(context)?, id)
                        .map_err(note_error)?,
                )?,
            })
        })
    }
    pub fn list_notes(
        &self,
        course_id: String,
        sections: Vec<String>,
    ) -> Result<Arc<Operation>, SdkError> {
        self.blocking(move |i| {
            Ok(OperationResult::Files {
                files: project(
                    i.core
                        .runtime
                        .notes
                        .at(i.files.clone())
                        .list(&i.core.store, &course_id, sections)
                        .map_err(note_error)?,
                )?,
            })
        })
    }
    /// What `source` opens as, for the course `course_id`.
    pub fn open_material(
        &self,
        course_id: String,
        source: String,
        download: bool,
        read_text: bool,
        limit: Option<u64>,
    ) -> Result<Arc<Operation>, SdkError> {
        self.start(false, move |i, _| async move {
            let service = app_core::course_materials::CourseMaterials::new(
                i.core.store.clone(),
                i.files.clone(),
                i.core.runtime.downloads.clone(),
            );
            Ok(OperationResult::Material {
                material: project(
                    service
                        .open(course_id, source, download, read_text, limit)
                        .await
                        .map_err(material_error)?,
                )?,
            })
        })
    }
    /// Saves a file a school page handed over (the WebView's download
    /// callback) into `directory`, the shell's staging folder: Core fetches
    /// it with its own session of that site and names it, and the shell moves
    /// it to the person's downloads. School hosts are reached only through a WebView or
    /// Core (`constraint/school-network-two-stacks`), never a system
    /// download service.
    pub fn save_school_file(
        &self,
        url: String,
        referer: Option<String>,
        content_disposition: Option<String>,
        mime_type: Option<String>,
        directory: String,
    ) -> Result<Arc<Operation>, SdkError> {
        self.start(false, move |i, _| async move {
            let request = app_core::school_files::SchoolFileRequest {
                url,
                referer,
                content_disposition,
                mime_type,
            };
            let file = i
                .core
                .runtime
                .downloads
                .save_school_file(request, directory.into())
                .await
                .map_err(|error| crate::error::coded(&error))?;
            Ok(OperationResult::SchoolFile {
                file: match file {
                    app_core::school_files::SchoolFile::Saved {
                        path,
                        name,
                        mime_type,
                        viewer,
                    } => SchoolFile::Saved {
                        path: path.to_string_lossy().into_owned(),
                        name,
                        mime_type,
                        viewer: crate::json::project_input(viewer)?,
                    },
                    app_core::school_files::SchoolFile::External { url } => {
                        SchoolFile::External { url }
                    }
                },
            })
        })
    }
    pub fn clean_materials(&self, days: u64) -> Result<Arc<Operation>, SdkError> {
        self.start(false, move |i, _| async move {
            let service = app_core::course_materials::CourseMaterials::new(
                i.core.store.clone(),
                i.files.clone(),
                i.core.runtime.downloads.clone(),
            );
            let count = service.clean(days).await.map_err(material_error)?;
            Ok(OperationResult::Text {
                value: count.to_string(),
            })
        })
    }
    pub fn school_browsing(&self, site: Option<SchoolSite>) -> Result<Arc<Operation>, SdkError> {
        self.blocking(move |i| {
            i.core
                .school_browser()?
                .user_browsing(project_input(site)?)?;
            Ok(OperationResult::Done)
        })
    }
    pub fn reload_school(&self, site: SchoolSite) -> Result<Arc<Operation>, SdkError> {
        self.blocking(move |i| {
            Ok(OperationResult::Flag {
                value: i.core.school_browser()?.reload(project_input(site)?)?,
            })
        })
    }
    /// The person's "Cancel, I'll sign in myself" while Core signs a school
    /// view in.
    pub fn cancel_school_sign_in(&self, site: SchoolSite) -> Result<Arc<Operation>, SdkError> {
        self.blocking(move |i| {
            Ok(OperationResult::Flag {
                value: i
                    .core
                    .school_browser()?
                    .cancel_sign_in(project_input(site)?)?,
            })
        })
    }
    pub fn back_school(&self, site: SchoolSite) -> Result<Arc<Operation>, SdkError> {
        self.blocking(move |i| {
            Ok(OperationResult::Flag {
                value: i.core.school_browser()?.back(project_input(site)?)?,
            })
        })
    }
    pub fn forward_school(&self, site: SchoolSite) -> Result<Arc<Operation>, SdkError> {
        self.blocking(move |i| {
            Ok(OperationResult::Flag {
                value: i.core.school_browser()?.forward(project_input(site)?)?,
            })
        })
    }
    pub fn set_cloud_automatic(&self, enabled: bool) -> Result<Arc<Operation>, SdkError> {
        self.start(false, move |i, _| async move {
            let (sync, services) = i.cloud()?;
            Ok(OperationResult::Cloud {
                state: project(sync.set_automatic(services.clone(), enabled).await?)?,
            })
        })
    }
    pub fn restore_cloud(&self, id: String) -> Result<Arc<Operation>, SdkError> {
        self.start(false, move |i, _| async move {
            let (sync, services) = i.cloud()?;
            Ok(OperationResult::Cloud {
                state: project(sync.restore(services.clone(), id).await?)?,
            })
        })
    }
    /// Parser access also allows SDK consumers to validate public fixtures without network.
    pub fn parse_lms_resource(
        &self,
        html: String,
        response_url: String,
        module: String,
    ) -> Result<Arc<Operation>, SdkError> {
        self.blocking(move |_| {
            let url = crate::ports::parse_url(&response_url)?;
            let value = adpt_isct::lms::parse_resource_page(&html, &url, &module);
            Ok(OperationResult::Document {
                value: JsonValue(serde_json::to_value(value).map_err(|e| SdkError::Internal {
                    detail: e.to_string(),
                })?),
            })
        })
    }
    pub fn prepare_scanner(&self) -> Result<Arc<Operation>, SdkError> {
        #[cfg(feature = "ocr")]
        {
            self.blocking(|i| {
                i.matrix.warm_up().map_err(crate::matrix::scan_error)?;
                Ok(OperationResult::Done)
            })
        }
        #[cfg(not(feature = "ocr"))]
        {
            self.blocking(|_| Err(unavailable("OCR backend")))
        }
    }
    pub fn scan_matrix(&self, image: Vec<u8>) -> Result<Arc<Operation>, SdkError> {
        #[cfg(feature = "ocr")]
        {
            self.start_identified(true, move |inner, operation_id, cancel| async move {
                if cancel.is_cancelled() {
                    return Err(SdkError::Cancelled);
                }
                tokio::task::spawn_blocking(move || {
                    // The same driver as a camera frame: one detector, cut and model.
                    let scan = inner
                        .matrix
                        .scan_photo(&image, |completed, total| {
                            let _ = app_core::ports::EventSink::emit(
                                &*inner.events,
                                app_core::events::CoreEvent::OcrProgress {
                                    operation_id,
                                    completed: completed as u64,
                                    total: total as u64,
                                },
                            );
                            !cancel.is_cancelled()
                        })
                        .map_err(crate::matrix::scan_error)?;
                    Ok(OperationResult::Recognitions {
                        cells: scan.cells.into_iter().map(Into::into).collect(),
                    })
                })
                .await
                .map_err(app_core::runtime_tasks::RuntimeTaskError::from)?
            })
        }
        #[cfg(not(feature = "ocr"))]
        {
            let _ = image;
            self.blocking(|_| Err(unavailable("OCR backend")))
        }
    }
}

/// What became of a file a school page handed over (`save_school_file`).
#[derive(Clone, Debug, uniffi::Enum)]
pub enum SchoolFile {
    /// Staged at `path` under `name`; the shell moves it to Downloads.
    Saved {
        path: String,
        name: String,
        mime_type: String,
        /// How the app shows it once saved (Core's `file_preview`).
        viewer: Viewer,
    },
    /// Not on a school host: Core fetches only school files, so the shell
    /// opens it in the system browser.
    External { url: String },
}

/// Where this platform's releases come from, fixed at build time.
#[cfg(all(not(feature = "demo"), target_os = "android"))]
async fn fetch_release(
    running: &str,
) -> Result<Option<app_core::app_updates::MobileRelease>, app_core::app_updates::AppUpdateError> {
    app_core::app_updates::fetch_android(running).await
}

#[cfg(all(not(feature = "demo"), target_os = "ios"))]
async fn fetch_release(
    running: &str,
) -> Result<Option<app_core::app_updates::MobileRelease>, app_core::app_updates::AppUpdateError> {
    app_core::app_updates::fetch_app_store(running).await
}

/// Host builds (tests, binding generation) have no store to read.
#[cfg(all(
    not(feature = "demo"),
    not(any(target_os = "android", target_os = "ios"))
))]
async fn fetch_release(
    _running: &str,
) -> Result<Option<app_core::app_updates::MobileRelease>, app_core::app_updates::AppUpdateError> {
    Err(app_core::app_updates::AppUpdateError::Network(
        "This build has no update source.".into(),
    ))
}

const APP_UPDATE_NOT_CHECKED: OperationResult = OperationResult::AppUpdate {
    checked: false,
    release: None,
    prompt: false,
};

/// A newer release for this device: its version, where it comes from (the
/// APK on Android, the App Store page on iOS and iPadOS) and the changes its
/// release notes list, which the update prompt shows (empty when they could
/// not be read).
#[derive(Clone, Debug, uniffi::Record)]
pub struct AppRelease {
    pub version: String,
    pub url: String,
    pub notes: Vec<String>,
}

#[uniffi::export]
impl Session {
    /// The update check of a phone or tablet: a newer release, when a check
    /// is due after `last_checked` and this device's settings let it run, or
    /// now (`manual`). Core decides whether the release is offered in the
    /// prompt (`prompt`), skipping the version the person skipped. Android
    /// reads GitHub's release with its APK, which the shell hands to the
    /// system installer; iOS and iPadOS read the App Store listing, which the
    /// shell opens.
    pub fn check_app_update(
        &self,
        running: String,
        last_checked: Option<String>,
        manual: bool,
    ) -> Result<Arc<Operation>, SdkError> {
        // The demo scene never offers an update.
        #[cfg(feature = "demo")]
        {
            let _ = (running, last_checked, manual);
            self.start(false, |_, _| async { Ok(APP_UPDATE_NOT_CHECKED) })
        }
        #[cfg(not(feature = "demo"))]
        self.start(false, move |inner, _| async move {
            let workspace = inner.core.store.load_fields(&[])?;
            if !app_core::app_updates::check_now(
                &workspace,
                last_checked.as_deref(),
                app_core::clock::now(),
                manual,
            ) {
                return Ok(APP_UPDATE_NOT_CHECKED);
            }
            let found = fetch_release(&running)
                .await
                .map_err(|error| crate::error::coded(&error))?;
            let prompt = found.as_ref().is_some_and(|release| {
                app_core::app_updates::prompts(&workspace, &release.version, manual)
            });
            Ok(OperationResult::AppUpdate {
                checked: true,
                release: found.map(|release| AppRelease {
                    version: release.version,
                    url: release.url,
                    notes: release.notes,
                }),
                prompt,
            })
        })
    }
}

/// The campus map over the file Core downloaded. Each call runs off the
/// caller's thread like every other read: the first one unpacks the file.
/// Until the file is stored `has` answers false, so shells show no map, and
/// `open` and `search` fail as unavailable.
///
/// The page is Core's, one per session: the shell opens it (replacing any
/// other), sends each intent with the page from the scene, draws the scene
/// with the highest `revision` it has seen, and closes the page when it
/// leaves the screen. Intents for a replaced page answer `None`.
#[cfg(feature = "campus-map")]
#[uniffi::export]
impl Session {
    /// Whether the locally committed export can place a course room.
    pub fn campus_map_has(&self, room: String) -> Result<Arc<Operation>, SdkError> {
        self.blocking(move |i| {
            Ok(OperationResult::Flag {
                value: i.core.campus_map.has(&room)?,
            })
        })
    }
    /// Opens a map page on a room string, or on none to browse, replacing
    /// any other; answers its first scene. The page's id is taken now,
    /// before the file loads, so a close or a later open that comes first
    /// supersedes this one.
    pub fn campus_map_open(&self, room: Option<String>) -> Result<Arc<Operation>, SdkError> {
        let page = self.inner.core.campus_map.reserve();
        self.blocking(move |i| {
            Ok(OperationResult::CampusMapScene {
                scene: Some(project(i.core.campus_map.open(page, room.as_deref())?)?),
            })
        })
    }
    /// The places a search box's text names; the answer carries the text,
    /// so a shell drops answers to text since changed.
    pub fn campus_map_search(&self, page: u64, query: String) -> Result<Arc<Operation>, SdkError> {
        self.blocking(move |i| {
            Ok(OperationResult::CampusMapSearch {
                search: project(i.core.campus_map.search(page, &query)?)?,
            })
        })
    }
    /// One intent on an open page; answers the new scene, or `None` when
    /// nothing drawn changed.
    pub fn campus_map_send(
        &self,
        page: u64,
        data_hash: String,
        intent: CampusMapIntent,
    ) -> Result<Arc<Operation>, SdkError> {
        self.blocking(move |i| {
            let intent: app_core::campus_map::CampusMapIntent = project_input(intent)?;
            Ok(OperationResult::CampusMapScene {
                scene: project(i.core.campus_map.send(page, &data_hash, intent)?)?,
            })
        })
    }
    /// Sends one photo of the card's `photo_building_id`. `jpeg` is
    /// re-encoded from the camera's pixels, so it carries no EXIF; Core
    /// refuses anything else. Answers `Done` once the inbox stored it.
    pub fn campus_map_upload_photo(
        &self,
        building_id: String,
        jpeg: Vec<u8>,
    ) -> Result<Arc<Operation>, SdkError> {
        self.start(false, move |i, _| async move {
            i.core.campus_map.upload_photo(&building_id, jpeg).await?;
            Ok(OperationResult::Done)
        })
    }
    /// Forgets the page, and any open still loading; their scenes name
    /// nothing afterwards.
    pub fn campus_map_close(&self) {
        self.inner.core.campus_map.close();
    }
}

fn credential_backup_error(e: app_core::cloud_credentials::CredentialBackupError) -> SdkError {
    crate::error::coded(&e)
}

/// How many characters a new school-login backup password must have.
#[derive(Clone, Copy, Debug, uniffi::Record)]
pub(crate) struct CredentialPasswordLength {
    pub min: u32,
    pub max: u32,
}

#[uniffi::export]
pub(crate) fn credential_password_length() -> CredentialPasswordLength {
    let length = app_core::cloud_credentials::PASSWORD_LENGTH;
    CredentialPasswordLength {
        min: u32::try_from(length.min).unwrap_or(u32::MAX),
        max: u32::try_from(length.max).unwrap_or(u32::MAX),
    }
}

/// School logins in an encrypted Google Drive file, as on the desktop. Core
/// decides whether a password restores an existing backup or encrypts this
/// device's logins under a new one, and keeps it only when that succeeded.
#[uniffi::export]
impl Session {
    /// Whether this device holds the backup password.
    pub fn credential_backup_configured(&self) -> Result<Arc<Operation>, SdkError> {
        self.blocking(|i| {
            let files = i.credential_files()?;
            let backup =
                app_core::cloud_credentials::CredentialBackup::new(&i.credential_vault, &files);
            Ok(OperationResult::Flag {
                value: backup.configured().map_err(credential_backup_error)?,
            })
        })
    }
    /// Whether Drive holds a backup that some device made.
    pub fn credential_backup_exists(&self) -> Result<Arc<Operation>, SdkError> {
        self.start(false, |i, _| async move {
            let files = i.credential_files()?;
            let backup =
                app_core::cloud_credentials::CredentialBackup::new(&i.credential_vault, &files);
            Ok(OperationResult::Flag {
                value: backup.exists().await.map_err(credential_backup_error)?,
            })
        })
    }
    /// Restores the Drive backup with `password` on a device without one;
    /// otherwise encrypts this device's logins under `password`, a new one.
    /// Answers `restored` or `uploaded`. Restored logins reach sync through
    /// the sessions' own credential signal.
    pub fn enable_credential_backup(&self, password: String) -> Result<Arc<Operation>, SdkError> {
        self.start(false, move |i, _| async move {
            let files = i.credential_files()?;
            let backup =
                app_core::cloud_credentials::CredentialBackup::new(&i.credential_vault, &files);
            let outcome = backup
                .enable(&password, i.core.sessions())
                .await
                .map_err(credential_backup_error)?;
            Ok(OperationResult::Text {
                value: match outcome {
                    app_core::cloud_credentials::BackupOutcome::Restored => "restored",
                    app_core::cloud_credentials::BackupOutcome::Uploaded => "uploaded",
                }
                .into(),
            })
        })
    }
    /// Forgets this device's password; the Drive file stays for other devices.
    pub fn disable_credential_backup(&self) -> Result<Arc<Operation>, SdkError> {
        self.blocking(|i| {
            let files = i.credential_files()?;
            app_core::cloud_credentials::CredentialBackup::new(&i.credential_vault, &files)
                .disable()
                .map_err(credential_backup_error)?;
            Ok(OperationResult::Done)
        })
    }
}
