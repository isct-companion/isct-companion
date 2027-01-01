//! Service adapters share the session's Core, operation scope and platform ports.
use crate::operation::{on_a_blocking_thread, Operation, OperationResult};
#[cfg(not(feature = "ocr"))]
use crate::session::unavailable;
#[cfg(feature = "ocr")]
use crate::CoreEvent;
use crate::{
    json::{project, project_input},
    types::*,
    SdkError, Session,
};
use app_core::cloud::CredentialBackup;
use app_core::school::{SchoolBrowserEngine, SchoolBrowserError};
use std::sync::Arc;

/// LMS text as a read model gives it (`bodyHtml`), cut at its pictures.
#[uniffi::export]
pub fn lms_blocks(html: String) -> Result<Vec<LmsBlock>, SdkError> {
    project(app_core::views::lms_blocks(&html))
}

#[uniffi::export]
impl Session {
    /// What `source` opens as, for the course `course_id`.
    pub async fn open_material(
        &self,
        course_id: String,
        source: String,
        download: bool,
        read_text: bool,
        limit: Option<u64>,
    ) -> Result<Material, SdkError> {
        self.run(move |inner| async move {
            let materials = inner.core.course_files.materials()?;
            let opened = materials.open(course_id, source, download, read_text, limit);
            project(opened.await?)
        })
        .await
    }

    /// A picture of the course's text (`LmsBlock::Picture`), from the course
    /// folder or downloaded within the automatic download limit.
    pub async fn load_picture(
        &self,
        course_id: String,
        source: String,
    ) -> Result<Material, SdkError> {
        self.run(move |inner| async move {
            let materials = inner.core.course_files.materials()?;
            project(materials.preview(course_id, source, false, false).await?)
        })
        .await
    }

    /// Saves a file a school page handed over (the WebView's download
    /// callback) into `directory`, the shell's staging folder: Core fetches
    /// it with its own session of that site and names it, and the shell moves
    /// it to the person's downloads. School hosts are reached only through a WebView or
    /// Core (`constraint/school-network-two-stacks`), never a system
    /// download service.
    pub async fn save_school_file(
        &self,
        url: String,
        referer: Option<String>,
        content_disposition: Option<String>,
        mime_type: Option<String>,
        directory: String,
    ) -> Result<SchoolFile, SdkError> {
        let request = app_core::school::SchoolFileRequest {
            url,
            referer,
            content_disposition,
            mime_type,
        };
        self.run(move |inner| async move {
            let downloads = &inner.core.runtime.downloads;
            let file = downloads.save_school_file(request, directory.into());
            file.await?.try_into()
        })
        .await
    }

    pub fn reload_school(&self, site: SchoolSite) -> Result<(), SdkError> {
        self.on_school_page(site, |browser, site| browser.reload(site))
    }

    /// The person's "Cancel, I'll sign in myself" while Core signs a school
    /// view in.
    pub fn cancel_school_sign_in(&self, site: SchoolSite) -> Result<(), SdkError> {
        self.on_school_page(site, |browser, site| browser.cancel_sign_in(site))
    }

    pub fn back_school(&self, site: SchoolSite) -> Result<(), SdkError> {
        self.on_school_page(site, |browser, site| browser.back(site))
    }

    pub fn forward_school(&self, site: SchoolSite) -> Result<(), SdkError> {
        self.on_school_page(site, |browser, site| browser.forward(site))
    }

    pub async fn set_cloud_automatic(&self, enabled: bool) -> Result<SyncState, SdkError> {
        self.run(move |inner| async move {
            let (sync, services) = inner.cloud()?;
            project(sync.set_automatic(services.clone(), enabled).await?)
        })
        .await
    }

    /// What `restore_cloud` would change on this device; changes nothing.
    pub async fn preview_cloud_restore(&self, id: String) -> Result<RestorePreview, SdkError> {
        self.run(move |inner| async move {
            let (sync, services) = inner.cloud()?;
            project(sync.preview_restore(services.clone(), id).await?)
        })
        .await
    }

    pub async fn restore_cloud(&self, id: String) -> Result<SyncState, SdkError> {
        self.run(move |inner| async move {
            let (sync, services) = inner.cloud()?;
            project(sync.restore(services.clone(), id).await?)
        })
        .await
    }

    /// Loads the model and warms it up, which the first scan would wait for.
    pub async fn prepare_scanner(&self) -> Result<(), SdkError> {
        #[cfg(feature = "ocr")]
        {
            self.run_blocking(|inner| Ok(inner.matrix.warm_up()?)).await
        }
        #[cfg(not(feature = "ocr"))]
        {
            self.inner.check_open()?;
            Err(unavailable("OCR backend"))
        }
    }

    pub fn scan_matrix(&self, image: Vec<u8>) -> Result<Arc<Operation>, SdkError> {
        #[cfg(feature = "ocr")]
        {
            self.start(true, move |inner, operation_id, cancel| {
                on_a_blocking_thread(move || {
                    if cancel.is_cancelled() {
                        return Err(SdkError::new(
                            ErrorCode::Cancelled,
                            "The operation was cancelled.",
                        ));
                    }
                    // The same driver as a camera frame: one detector, cut and model.
                    let scan = inner.matrix.scan_photo(&image, |completed, total| {
                        let _ = inner.events.publish(CoreEvent::OcrProgress {
                            operation_id,
                            completed: completed as u64,
                            total: total as u64,
                        });
                        !cancel.is_cancelled()
                    })?;
                    Ok(OperationResult::Recognitions {
                        cells: scan.cells.into_iter().map(Into::into).collect(),
                    })
                })
            })
        }
        #[cfg(not(feature = "ocr"))]
        {
            let _ = image;
            self.start(true, |_, _, _| async { Err(unavailable("OCR backend")) })
        }
    }
}

impl Session {
    /// Something the person did with the page of `site`; how the page took it
    /// arrives with the page.
    fn on_school_page(
        &self,
        site: SchoolSite,
        act: fn(
            &SchoolBrowserEngine,
            app_core::school::SchoolSite,
        ) -> Result<bool, SchoolBrowserError>,
    ) -> Result<(), SdkError> {
        self.hand_over(move |inner| {
            on_a_blocking_thread(move || {
                act(&inner.core.school_browser()?, project_input(site)?)?;
                Ok(())
            })
        })
    }
}

impl TryFrom<app_core::school::SchoolFile> for SchoolFile {
    type Error = SdkError;

    fn try_from(file: app_core::school::SchoolFile) -> Result<Self, SdkError> {
        use app_core::school::SchoolFile as Core;
        Ok(match file {
            Core::Saved { path, name, mime_type, viewer } => Self::Saved {
                path: path.to_string_lossy().into_owned(),
                name,
                mime_type,
                viewer: project(viewer)?,
            },
            Core::External { url } => Self::External { url },
        })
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

#[uniffi::export]
impl Session {
    pub fn start_app_updates(&self) {
        self.inner
            .core
            .start_app_updates(self.inner.app_version.clone());
    }

    /// What the update checks know now; read on start, then follow
    /// `AppUpdate` events.
    pub fn app_update(&self) -> Result<AppUpdate, SdkError> {
        let update = self.inner.core.app_update()?;
        crate::json::project_input(update)
    }

    /// "Later" on the update prompt: Core stops offering `version` for this
    /// run and says so in an `AppUpdate` event.
    pub fn set_app_update_aside(&self, version: String) -> Result<(), SdkError> {
        Ok(self.inner.core.set_app_update_aside(version)?)
    }

    /// The person's update check: now, whatever the settings say. Its
    /// release shows where they asked, not in the prompt.
    pub async fn check_app_update(&self) -> Result<(), SdkError> {
        self.run(|inner| async move { Ok(inner.core.check_app_update().await?) })
            .await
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
    pub async fn campus_map_has(&self, room: String) -> Result<bool, SdkError> {
        self.run_blocking(move |inner| Ok(inner.core.campus_map.has(&room)?))
            .await
    }

    /// Opens a map page on a room string, or on none to browse, replacing
    /// any other; answers its first scene. The page's id is taken now,
    /// before the file loads, so a close or a later open that comes first
    /// supersedes this one.
    pub async fn campus_map_open(&self, room: Option<String>) -> Result<CampusMapScene, SdkError> {
        let page = self.inner.core.campus_map.reserve();
        self.run_blocking(move |inner| project(inner.core.campus_map.open(page, room.as_deref())?))
            .await
    }

    /// The places a search box's text names; the answer carries the text,
    /// so a shell drops answers to text since changed.
    pub async fn campus_map_search(
        &self,
        page: u64,
        query: String,
    ) -> Result<CampusMapSearch, SdkError> {
        self.run_blocking(move |inner| project(inner.core.campus_map.search(page, &query)?))
            .await
    }

    /// One intent on an open page; answers the new scene, or `None` when
    /// nothing drawn changed.
    pub async fn campus_map_send(
        &self,
        page: u64,
        data_hash: String,
        intent: CampusMapIntent,
    ) -> Result<Option<CampusMapScene>, SdkError> {
        self.run_blocking(move |inner| {
            let intent = project_input(intent)?;
            project(inner.core.campus_map.send(page, &data_hash, intent)?)
        })
        .await
    }

    /// Sends one photo of the card's `photo_building_id`. `jpeg` is
    /// re-encoded from the camera's pixels, so it carries no EXIF; Core
    /// refuses anything else. Returns once the inbox stored it.
    pub async fn campus_map_upload_photo(
        &self,
        building_id: String,
        jpeg: Vec<u8>,
    ) -> Result<(), SdkError> {
        self.run(move |inner| async move {
            let upload = inner.core.campus_map.upload_photo(&building_id, jpeg);
            Ok(upload.await?)
        })
        .await
    }

    /// Forgets the page, and any open still loading; their scenes name
    /// nothing afterwards.
    pub fn campus_map_close(&self) {
        self.inner.core.campus_map.close();
    }
}

/// How many characters a new school-login backup password must have.
#[derive(Clone, Copy, Debug, uniffi::Record)]
pub(crate) struct CredentialPasswordLength {
    pub min: u32,
    pub max: u32,
}

#[uniffi::export]
pub(crate) fn credential_password_length() -> CredentialPasswordLength {
    let length = app_core::cloud::PASSWORD_LENGTH;
    CredentialPasswordLength {
        min: u32::try_from(length.min).unwrap_or(u32::MAX),
        max: u32::try_from(length.max).unwrap_or(u32::MAX),
    }
}

/// School logins in an encrypted Google Drive file, as on the desktop. Core
/// decides what a password does and keeps it only when that succeeded.
#[uniffi::export]
impl Session {
    pub async fn credential_backup_state(&self) -> Result<CredentialBackupState, SdkError> {
        self.run(|inner| async move {
            let files = inner.credential_files()?;
            let backup = CredentialBackup::new(&inner.credential_vault, &files);
            project(backup.state().await?)
        })
        .await
    }

    /// Opens an existing copy with `password` and adds the logins this device
    /// lacks; without one, encrypts this device's logins under `password`, a
    /// new one. Restored logins reach sync through the sessions' own
    /// credential signal.
    pub async fn enable_credential_backup(&self, password: String) -> Result<(), SdkError> {
        self.run(move |inner| async move {
            let files = inner.credential_files()?;
            let backup = CredentialBackup::new(&inner.credential_vault, &files);
            Ok(backup.enable(&password, inner.core.sessions()).await?)
        })
        .await
    }

    /// Encrypts the copy again under `new`, once `current` has opened it.
    pub async fn change_credential_backup_password(
        &self,
        current: String,
        new: String,
    ) -> Result<(), SdkError> {
        self.run(move |inner| async move {
            let files = inner.credential_files()?;
            let backup = CredentialBackup::new(&inner.credential_vault, &files);
            let change = backup.change_password(&current, &new, inner.core.sessions());
            Ok(change.await?)
        })
        .await
    }

    /// Forgets this device's password; the Drive file stays for other devices.
    pub async fn disable_credential_backup(&self) -> Result<(), SdkError> {
        self.run_blocking(|inner| {
            let files = inner.credential_files()?;
            Ok(CredentialBackup::new(&inner.credential_vault, &files).disable()?)
        })
        .await
    }

    /// Deletes the Drive file, which turns the sync off on every device.
    pub async fn delete_credential_backup(&self) -> Result<(), SdkError> {
        self.run(|inner| async move {
            let files = inner.credential_files()?;
            let backup = CredentialBackup::new(&inner.credential_vault, &files);
            Ok(backup.delete().await?)
        })
        .await
    }
}
