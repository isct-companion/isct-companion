//! The school's pages in the app: opening one, what the person does with it, and
//! the files it hands over.
use crate::{
    json::{project, project_input},
    types::{
        SchoolOtpIntent, SchoolSite, SchoolWebEntry, SchoolWebPage, SchoolWebResult, Viewer,
        WorkspaceCommit,
    },
    SdkError, Session,
};
use app_core::school::{SchoolBrowserEngine, SchoolBrowserError};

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

#[uniffi::export]
impl Session {
    /// Dispatch the UI intent in arrival order. Network and WebView work
    /// continue on their existing transports after this returns.
    pub fn open_school(
        &self,
        site: SchoolSite,
        surface: String,
        entry: SchoolWebEntry,
    ) -> Result<SchoolWebResult, SdkError> {
        self.inner.check_open()?;
        let browser = self.inner.core.school_browser()?;
        // A view passes through other sites' pages, so every site's styles
        // reach the browser before any opens.
        self.inner.core.apply_school_page_styles();
        project(browser.open(project_input(site)?, &surface, project_input(entry)?)?)
    }

    pub fn leave_school(&self, surface: String) -> Result<(), SdkError> {
        self.inner.check_open()?;
        self.inner.core.school_browser()?.leave(&surface)?;
        Ok(())
    }

    /// The page the person sees of `site`. Read it after subscribing to
    /// events and keep the higher `revision` of it and `SchoolWebPage`.
    pub async fn school_web_page(&self, site: SchoolSite) -> Result<SchoolWebPage, SdkError> {
        self.run_blocking(move |inner| {
            project(inner.core.school_browser()?.page(project_input(site)?))
        })
        .await
    }

    pub fn reload_school(&self, site: SchoolSite) -> Result<(), SdkError> {
        self.on_school_page(site, |browser, site| browser.reload(site))
    }

    pub fn back_school(&self, site: SchoolSite) -> Result<(), SdkError> {
        self.on_school_page(site, |browser, site| browser.back(site))
    }

    pub fn forward_school(&self, site: SchoolSite) -> Result<(), SdkError> {
        self.on_school_page(site, |browser, site| browser.forward(site))
    }

    /// The person's "Cancel, I'll sign in myself" while Core signs a school
    /// view in.
    pub fn cancel_school_sign_in(&self, site: SchoolSite) -> Result<(), SdkError> {
        self.on_school_page(site, |browser, site| browser.cancel_sign_in(site))
    }

    /// What the person chose in the OTP setup `id`; its next step arrives with
    /// the page.
    pub async fn school_otp_intent(
        &self,
        id: u64,
        intent: SchoolOtpIntent,
    ) -> Result<(), SdkError> {
        self.run_blocking(move |inner| {
            let browser = inner.core.school_browser()?;
            browser.school_otp_intent(id, project_input(intent)?)?;
            Ok(())
        })
        .await
    }

    /// The styles switch a school page shows (`SchoolWebPage::styles`):
    /// turns this device's styles for the site of the page in front on or off
    /// and reloads the open pages of that site. Answers the commit like
    /// `commit`; the page's new switch arrives as `SchoolWebPage`.
    pub async fn set_school_page_styles(
        &self,
        site: SchoolSite,
        on: bool,
    ) -> Result<WorkspaceCommit, SdkError> {
        self.run_blocking(move |inner| {
            project(
                inner
                    .core
                    .set_school_page_styles(project_input(site)?, on)?,
            )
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
        // As with open and leave, dispatch before returning. The engine
        // schedules any sign-in and the native view performs the navigation.
        self.inner.check_open()?;
        act(&self.inner.core.school_browser()?, project_input(site)?)?;
        Ok(())
    }
}
