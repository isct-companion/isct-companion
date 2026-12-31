//! Opens the app: its data, Core with the shell's ports, the school views, and
//! at last the main window.
use crate::school_web::SchoolWebController;
use crate::{
    agent_server::AgentAccess,
    cloud::DesktopCloudService,
    cloud_sync::CloudSync,
    core_ports::{self, DesktopRuntime},
    desktop_updates, lms_files, main_window, native_dialog, school_browser_native, school_cookies,
    secrets,
};
use app_core::{
    school::{SchoolAuthService, SchoolBrowserError},
    store::DataStore,
    Core,
};
use std::{io::Error, path::Path, sync::Arc};
use tauri::{App, Manager};

pub(crate) fn open(app: &mut App) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_os = "macos")]
    if let Some(main) = objc2::MainThreadMarker::new() {
        crate::notifications_macos::install(main);
    }
    let data = app.path().app_data_dir()?;
    app.manage(open_store(&data));
    let vault = secrets::vault(app.handle()).map_err(Error::other)?;
    app.manage(DesktopCloudService::new(vault.clone()).map_err(Error::other)?);
    // The demo scene's school accounts live in memory only.
    #[cfg(feature = "demo")]
    let school_auth = SchoolAuthService::demo().map_err(Error::other)?;
    #[cfg(not(feature = "demo"))]
    let school_auth = SchoolAuthService::with_status_cache(
        vault.clone(),
        data.join(app_core::school::STATUS_FILE),
    );
    open_core(app, Arc::new(school_auth));
    #[cfg(not(feature = "demo"))]
    crate::exam_share::open(app.handle(), vault);
    open_school_views(app)?;
    let core = core_ports::core(app.handle());
    core.course_files
        .start(lms_files::default_root(app.handle())?)?;
    // Before the runtime starts syncing: the scene is in place by the
    // first read.
    #[cfg(feature = "demo")]
    if let Err(error) = app_core::demo::seed(&core) {
        log::error!(target: "isct_companion_lib", "[demo] {error}");
        native_dialog::fatal(&format!("The demo scene could not be written: {error}"));
        std::process::exit(1);
    }
    open_cloud_sync(app, &data)?;
    // The MCP listener exists only while Allow local agents is on;
    // Core starts, stops and retries it (`DesktopRuntime::start`).
    app.manage(AgentAccess::new(app.handle().clone()).map_err(Error::other)?);
    #[cfg(all(windows, tool = "campus-printer"))]
    crate::plugins::campus_printer::queue::start(app.handle());

    main_window::open(app)?;
    // After the main window exists: the initial focus fact and event
    // delivery both refer to it.
    DesktopRuntime::start(app.handle());
    desktop_updates::load_last_install(app.handle());
    Ok(())
}

/// Takes the data folder's lock first: a second copy of the app, a dev build
/// included, stops here and says why.
fn open_store(data: &Path) -> DataStore {
    match DataStore::initialize_dir(data.to_path_buf()) {
        Ok((store, _)) => store,
        Err(error) => {
            log::error!(target: "isct_companion_lib", "[data] {error}");
            native_dialog::fatal(&error.to_string());
            std::process::exit(1);
        }
    }
}

fn open_core(app: &App, school_auth: Arc<SchoolAuthService>) {
    app.manage(school_auth.clone());
    app_core::updates::set_app_version(&app.package_info().version.to_string());
    let core = Core::with_events(
        app.state::<DataStore>().inner().clone(),
        school_auth,
        Arc::new(core_ports::DesktopEvents(app.handle().clone())),
    );
    core.attach_owner_check(Arc::new(crate::owner_check::DeviceOwner(app.handle().clone())));
    app.manage(Arc::new(core));
}

fn open_school_views(app: &App) -> Result<(), SchoolBrowserError> {
    let core = core_ports::core(app.handle());
    let controller = tauri::async_runtime::block_on(async {
        let native = school_browser_native::NativeBrowser::new(app.handle().clone())?;
        // Windows reaches the cookie store through the school views.
        core.attach_web_cookies(Arc::new(school_cookies::DesktopWebCookies::new(
            app.handle().clone(),
            #[cfg(windows)]
            native.clone(),
        )));
        let engine = core.attach_school_browser(native.clone())?;
        Ok::<_, SchoolBrowserError>(SchoolWebController::new(native, engine))
    })?;
    app.manage(controller);
    Ok(())
}

fn open_cloud_sync(app: &App, data: &Path) -> Result<(), Error> {
    let clouds = app.state::<DesktopCloudService>();
    let authorized = clouds.authorized_providers().unwrap_or_default();
    let sync = CloudSync::new(data.join("cloud-sync.sqlite"), &authorized).map_err(Error::other)?;
    let journal = sync.0.clone();
    app.manage(sync);
    core_ports::runtime(app.handle())
        .attach_cloud(journal)
        .map_err(Error::other)
}
