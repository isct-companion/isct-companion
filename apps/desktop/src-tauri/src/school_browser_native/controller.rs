//! What the desktop's commands do with the school views.
use super::*;

/// Command-facing presentation adapter. Session and pull state lives in Core.
#[derive(Clone)]
pub(crate) struct SchoolWebController {
    native: Arc<NativeBrowser>,
    pub(crate) engine: SchoolBrowserEngine,
}
impl SchoolWebController {
    pub(crate) fn new(native: Arc<NativeBrowser>, engine: SchoolBrowserEngine) -> Self {
        Self { native, engine }
    }
    pub(crate) fn configure(
        &self,
        app: &AppHandle,
        policy: SchoolWebPolicy,
    ) -> Result<bool, CommandError> {
        use tauri::Manager;
        self.engine
            .configure_restore(
                policy.restore_across_restarts,
                app.path()
                    .app_data_dir()
                    .map_err(failed(ErrorCode::Storage))?
                    .join("school-web-restore.json"),
            )
            .map_err(CommandError::from)
    }
    pub(crate) fn set_bounds(&self, bounds: WebBounds) -> Result<bool, CommandError> {
        self.native
            .presentation
            .lock()
            .map_err(failed(ErrorCode::Internal))?
            .bounds = bounds.sanitized();
        self.native.send(Operation::Place)?;
        Ok(true)
    }
    /// The app leaves its web routes: no site stays on screen.
    pub(crate) fn hide_all(&self) -> Result<bool, CommandError> {
        self.engine.leave_screen()?;
        self.native
            .apply_visibility()
            .map_err(failed(ErrorCode::Platform))?;
        Ok(true)
    }
    /// `surface` stops showing its site; Core ignores a surface that no
    /// longer presents it.
    pub(crate) fn leave(&self, surface: &str) -> Result<bool, CommandError> {
        self.engine.leave(surface)?;
        Ok(true)
    }
    pub(crate) fn open(
        &self,
        site: SchoolSite,
        bounds: Option<WebBounds>,
        surface: &str,
        entry: SchoolWebEntry,
    ) -> Result<SchoolWebResult, CommandError> {
        if let Some(bounds) = bounds {
            self.native
                .presentation
                .lock()
                .map_err(failed(ErrorCode::Internal))?
                .bounds = bounds.sanitized();
        }
        self.engine
            .open(site, surface, entry)
            .map_err(CommandError::from)
    }
    pub(crate) fn close_popup(&self, site: SchoolSite) -> Result<bool, CommandError> {
        self.engine.close_popup(site).map_err(CommandError::from)
    }
    pub(crate) fn set_zoom(&self, site: SchoolSite, scale: f64) -> Result<bool, CommandError> {
        if !scale.is_finite() {
            return Err(CommandError::new(
                ErrorCode::InvalidInput,
                "the view scale must be finite",
            ));
        }
        let scale = scale.clamp(0.5, 2.);
        let views: Vec<_> = {
            let mut p = self
                .native
                .presentation
                .lock()
                .map_err(failed(ErrorCode::Internal))?;
            p.zoom = Some(scale);
            let apart = p.apart.values().filter(|apart| apart.over.contains(&site));
            p.views
                .get(&site)
                .into_iter()
                .chain(apart.filter_map(|apart| apart.view.as_ref()))
                .map(|view| view.native.clone())
                .collect()
        };
        if views.is_empty() {
            return Ok(false);
        }
        for view in views {
            view.set_zoom(scale).map_err(failed(ErrorCode::Platform))?;
        }
        self.native.app().and_then(|app| {
            app.run_on_main_thread(move || host::zoom_popups(site, scale))
                .map_err(|e| BrowserError::Dispatch(e.to_string()))
        })?;
        Ok(true)
    }
}
