#![recursion_limit = "256"]

#[cfg(not(any(
    target_os = "macos",
    all(target_os = "windows", target_arch = "x86_64")
)))]
compile_error!(
    "The IsctCompanion desktop app is built for macOS and 64-bit x64 Windows 10 or later only (AGENTS.md)."
);
// The demo scene runs only as the demo app: `build.rs` ties this crate's
// `demo` feature to the demo identifier, and this ties Core's to this one.
const _: () = assert!(
    app_core::DEMO == cfg!(feature = "demo"),
    "app-core's `demo` feature must match the desktop app's"
);

#[cfg(all(feature = "dev-school-drag-diagnostics", not(debug_assertions)))]
compile_error!("the `dev-school-drag-diagnostics` feature is for debug builds only");

use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

use app_core::error_code::ErrorCode;
use cloud::DesktopCloudService;
use school_auth::SchoolAuthService;
use school_web::SchoolWebController;
use secrets::OsSecretVault;

mod agent_server;
mod cloud;
mod cloud_sync;
mod command_error;
mod downloads;
mod exam_files;
mod course_reviews;
mod exam_share;
pub(crate) use command_error::{failed, CommandError};
mod commands;
mod desktop_updates;
mod file_share;
#[cfg(target_os = "macos")]
mod file_share_macos;
#[cfg(target_os = "windows")]
mod file_share_windows;
pub use app_core::contracts;
pub use app_core::data;
#[cfg(target_os = "macos")]
mod icloud;
use app_core::kyomu_guide;
use app_core::lifecycle;
mod lms_files;
mod lms_protocol;
mod native_dialog;
mod native_text;
#[cfg(target_os = "macos")]
mod notifications_macos;
mod plugins;
use app_ocr as matrix_ocr;
mod core_ports;
pub(crate) use app_core::school_auth;
mod owner_check;
#[cfg(target_os = "macos")]
mod owner_check_macos;
#[cfg(target_os = "windows")]
mod owner_check_windows;
mod school_browser_native;
mod school_cookies;
mod school_downloads;
mod school_web;
#[cfg(target_os = "macos")]
mod school_webkit;
#[cfg(windows)]
mod school_webview2;
mod secret_clipboard;
#[cfg(target_os = "macos")]
mod secret_clipboard_macos;
#[cfg(target_os = "windows")]
mod secret_clipboard_windows;
mod secrets;
mod system_events;
#[cfg(target_os = "macos")]
mod traffic_lights_macos;
#[cfg(target_os = "macos")]
mod widgets_macos;
mod window_close;
#[cfg(target_os = "macos")]
mod window_close_macos;
#[cfg(target_os = "windows")]
mod window_close_windows;
mod workspaces;

/// The frontend's build-time identity: shell kind and operating system, both
/// fixed when this binary is compiled, so the UI never sniffs user agents.
/// The window material is decided here too, once, before the page loads.
fn native_bootstrap() -> String {
    format!(
        "Object.defineProperty(window,'__ISCT_COMPANION_NATIVE_TARGET__',{{value:'native-desktop',writable:false,configurable:false}});\
         Object.defineProperty(window,'__ISCT_COMPANION_NATIVE_OS__',{{value:'{}',writable:false,configurable:false}});\
         Object.defineProperty(window,'__ISCT_COMPANION_WINDOW_MATERIAL__',{{value:'{}',writable:false,configurable:false}});         Object.defineProperty(window,'__ISCT_COMPANION_TOOLS__',{{value:Object.freeze({}),writable:false,configurable:false}});{}",
        std::env::consts::OS,
        window_material().unwrap_or(""),
        plugins::tools_json(),
        demo_clock()
    )
}

/// The demo scene's clock offset for the page (`wallNow`); a normal build's
/// page reads the system clock.
#[cfg(feature = "demo")]
fn demo_clock() -> String {
    format!(
        "Object.defineProperty(window,'__ISCT_COMPANION_CLOCK_OFFSET_MS__',{{value:{},writable:false,configurable:false}});",
        app_core::clock::offset().num_milliseconds()
    )
}

#[cfg(not(feature = "demo"))]
fn demo_clock() -> &'static str {
    ""
}

/// The system material drawn behind the transparent page, which then keeps
/// only its content opaque (styles.css `[data-window-material]`).
#[cfg(target_os = "windows")]
fn window_material() -> Option<&'static str> {
    // Windows 11 is build 22000; earlier builds have no Mica, and a
    // transparent window there would show the desktop through.
    (windows_version::OsVersion::current().build >= 22000).then_some("mica")
}

#[cfg(not(target_os = "windows"))]
fn window_material() -> Option<&'static str> {
    None
}

fn require_local_main(webview: &tauri::Webview) -> Result<(), CommandError> {
    if webview.label() != "main" {
        return Err(CommandError::new(
            ErrorCode::WriteDenied,
            "native commands are restricted to the local main webview",
        ));
    }
    require_bundled_origin(webview)
}

/// The caller shows the bundled application, not a school page or any
/// other origin.
fn require_bundled_origin(webview: &tauri::Webview) -> Result<(), CommandError> {
    let url = webview.url().map_err(failed(ErrorCode::WriteDenied))?;
    let packaged = (url.scheme() == "tauri" && url.host_str() == Some("localhost"))
        || (url.scheme() == "http" && url.host_str() == Some("tauri.localhost"));
    #[cfg(debug_assertions)]
    let trusted = packaged
        || (url.scheme() == "http"
            && url.host_str() == Some("localhost")
            && url.port() == Some(4173));
    #[cfg(not(debug_assertions))]
    let trusted = packaged;
    if !trusted {
        return Err(CommandError::new(
            ErrorCode::WriteDenied,
            "native command caller is not the bundled application origin",
        ));
    }
    Ok(())
}

/// Where a window of the bundled application loads it from.
#[cfg(dev)]
fn app_url() -> WebviewUrl {
    WebviewUrl::External(
        tauri::Url::parse("http://localhost:4173").expect("the local Vite URL is valid"),
    )
}

#[cfg(not(dev))]
fn app_url() -> WebviewUrl {
    WebviewUrl::App("index.html".into())
}

/// SQLite-backed commands run on a blocking thread so a slow query never stalls
/// WebView frames on the main thread. They stay serialized with each other, as
/// they were when Tauri ran them on the main thread.
async fn run_data_command<T, F>(work: F) -> Result<T, CommandError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, CommandError> + Send + 'static,
{
    static DATA_COMMANDS: std::sync::Mutex<()> = std::sync::Mutex::new(());
    run_blocking(Some(&DATA_COMMANDS), work).await
}

/// Read models Core answers from its pooled read connections, its view
/// cache and its own caches, all safe to share with a commit in progress.
/// They run outside the data command lock, so a write such as adding a
/// course never queues behind the searches typing sends.
async fn run_read_command<T, F>(work: F) -> Result<T, CommandError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, CommandError> + Send + 'static,
{
    run_blocking(None, work).await
}

async fn run_blocking<T, F>(
    serialized: Option<&'static std::sync::Mutex<()>>,
    work: F,
) -> Result<T, CommandError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, CommandError> + Send + 'static,
{
    let queued_at = std::time::Instant::now();
    tauri::async_runtime::spawn_blocking(move || {
        let _serialized = serialized.map(|lock| {
            lock.lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
        });
        let started = std::time::Instant::now();
        let result = work();
        if std::env::var_os("ISCT_TRACE_READS").is_some() {
            log::info!(
                "[native-data] op={} queue_ms={} work_ms={} ok={}",
                std::any::type_name::<F>(),
                started.duration_since(queued_at).as_millis(),
                started.elapsed().as_millis(),
                result.is_ok()
            );
        }
        result
    })
    .await
    .map_err(CommandError::join)?
}

#[cfg(target_os = "macos")]
fn owned_macos_menu(app: &tauri::AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{Menu, MenuItem};
    let menu = Menu::default(app)?;
    let entries = menu.items()?;
    let app_menu = entries
        .first()
        .and_then(|item| item.as_submenu())
        .ok_or_else(|| std::io::Error::other("The application menu is unavailable."))?;
    let items = app_menu.items()?;
    let position = items
        .len()
        .checked_sub(1)
        .ok_or_else(|| std::io::Error::other("The application Quit item is unavailable."))?;
    let label = items[position]
        .as_predefined_menuitem()
        .ok_or_else(|| std::io::Error::other("The application Quit item is not predefined."))?
        .text()?;
    // Cocoa's predefined Quit calls terminate: directly, bypassing ExitRequested.
    // Keep the native menu, but route Quit / Cmd-Q through our owned shutdown.
    app_menu.remove_at(position)?;
    app_menu.append(&MenuItem::with_id(
        app,
        "owned-quit",
        label,
        true,
        Some("CmdOrCtrl+Q"),
    )?)?;
    Ok(menu)
}

pub fn run() {
    // A debug binary built outside `scripts/desktop/tauri.mjs` (say `cargo
    // run`) has neither the development identifier nor the release
    // entitlements: it would use the release app's data folder and credential
    // service, and the release app would take its login-keychain items for
    // old ones to migrate.
    if cfg!(all(debug_assertions, not(isolated_dev), not(icloud))) {
        eprintln!("Run the desktop app with `yarn desktop:dev` (or `yarn desktop:build --debug`).");
        std::process::exit(1);
    }
    let _ = app_core::diagnostics::initialize();
    let builder = tauri::Builder::default();
    // Registered first, so a second launch hands over before anything starts.
    #[cfg(target_os = "windows")]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
        window_close::show_main(app);
    }));
    #[cfg(target_os = "macos")]
    let builder = builder
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            window_close::show_main(app);
            for url in args.iter().filter_map(|arg| tauri::Url::parse(arg).ok()) {
                widgets_macos::opened(app, &url);
            }
        }))
        .manage(widgets_macos::WidgetLinks::default());
    let builder = builder
        .register_asynchronous_uri_scheme_protocol("lmsfile", |context, request, responder| {
            log::info!(
                "[lms-file] protocol {} from {}",
                request.method(),
                context.webview_label()
            );
            if context.webview_label() != "main" {
                responder.respond(
                    tauri::http::Response::builder()
                        .status(tauri::http::StatusCode::BAD_REQUEST)
                        .header(tauri::http::header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                        .header("X-Isct-Reason", "invalid")
                        .body(br#"{"reason":"invalid"}"#.to_vec())
                        .unwrap_or_else(|_| tauri::http::Response::new(Vec::new())),
                );
                return;
            }
            let app = context.app_handle().clone();
            tauri::async_runtime::spawn(async move {
                responder.respond(lms_protocol::handle(app, request).await);
            });
        })
        // Tauri runs every plugin's page script in every webview, school
        // pages included, and school pages must run none: a plugin added here
        // must not inject one. This one's link script is turned off (it sent
        // `target="_blank"` clicks to an IPC call no school page may make);
        // school views open windows through their native host, the shell's
        // links through the `open_external` command.
        .plugin(
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        .plugin(tauri_plugin_secure_storage::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .manage(core_ports::DesktopRuntime::default())
        .manage(commands::matrix_camera::MatrixScan::default())
        .manage(exam_share::UploadSelection::default())
        .manage(exam_files::ExamFiles::default())
        .manage(downloads::Downloads::default())
        .manage(desktop_updates::DesktopUpdates::default())
        .plugin(tauri_plugin_updater::Builder::new().build());
    let builder = plugins::register(builder);
    #[cfg(target_os = "macos")]
    let builder = builder.menu(owned_macos_menu).on_menu_event(|app, event| {
        if event.id() == "owned-quit" {
            app.exit(0);
        }
    });
    let builder = builder.on_window_event(|window, event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            window_close::close_requested(window, api);
        }
        if matches!(event, tauri::WindowEvent::Resized(_))
            && window.label() == "main"
            && window.is_minimized().unwrap_or(false)
        {
            commands::saved_secrets::hide(window.app_handle());
        }
        // AppKit lays the title bar out again on these.
        #[cfg(target_os = "macos")]
        if matches!(
            event,
            tauri::WindowEvent::Resized(_)
                | tauri::WindowEvent::Focused(_)
                | tauri::WindowEvent::ScaleFactorChanged { .. }
        ) && window.label() == "main"
        {
            traffic_lights_macos::place(window);
        }
    });
    builder
        .invoke_handler(tauri::generate_handler![
            #[cfg(target_os = "macos")]
            widgets_macos::widget_frontend_ready,
            commands::platform::check_app_update,
            commands::platform::set_app_update_aside,
            commands::platform::download_app_update,
            commands::platform::app_update_state,
            commands::platform::install_app_update,
            commands::platform::runtime_capabilities,
            commands::diagnostics::watch_application_logs,
            commands::diagnostics::export_application_logs,
            commands::diagnostics::open_feedback_form,
            commands::diagnostics::open_project_link,
            commands::diagnostics::device_description,
            commands::diagnostics::copy_application_logs,
            commands::diagnostics::application_error,
            lms_files::course_storage_info,
            lms_files::choose_course_storage,
            lms_files::save_course_note,
            lms_files::read_course_note,
            lms_files::move_course_note,
            lms_files::list_course_notes,
            lms_files::open_course_material,
            lms_files::open_course_file,
            file_share::copy_course_file,
            file_share::share_course_file,
            lms_files::clean_course_materials,
            workspaces::assignment_workspace,
            workspaces::create_assignment_workspace,
            workspaces::open_workspace,
            workspaces::set_workspace_submission,
            workspaces::prepare_workspace_submission,
            workspaces::delete_workspace,
            workspaces::clean_workspaces,
            commands::platform::recognize_matrix_image,
            commands::matrix_camera::begin_matrix_camera,
            commands::matrix_camera::track_matrix_camera_frame,
            commands::matrix_camera::capture_matrix_keyframe,
            commands::matrix_camera::process_matrix_camera,
            commands::matrix_camera::stop_matrix_camera,
            commands::school::open_external,
            commands::school::resolve_school_url,
            commands::school::configure_school_web_policy,
            commands::school::open_school_site,
            commands::school::school_web_page,
            commands::school::set_school_page_styles,
            commands::school::school_otp_intent,
            commands::school::set_school_web_bounds,
            commands::school::hide_school_web,
            commands::school::leave_school_web,
            commands::school::reload_school_web,
            commands::school::cancel_school_web_sign_in,
            commands::school::navigate_school_web,
            commands::school::school_web_back,
            commands::school::school_web_forward,
            commands::school::close_school_web_popup,
            downloads::reveal_download,
            commands::school::set_school_web_zoom,
            commands::school::set_kyomu_guide,
            commands::sync::sync_hint,
            commands::sync::sync_snapshot,
            commands::school_auth::school_credential_status,
            commands::school_auth::connect_school,
            commands::school_auth::retry_school,
            commands::school_auth::delete_school_credentials,
            commands::school_auth::school_otp_code,
            commands::saved_secrets::read_saved_secret,
            commands::saved_secrets::copy_saved_secret,
            commands::saved_secrets::copy_shown_secret,
            commands::saved_secrets::copy_otp_draft,
            commands::school_auth::import_school_otp,
            commands::school_auth::parse_school_matrix,
            commands::school_auth::school_session_snapshot,
            commands::notifications::request_notification_permission,
            commands::notifications::notification_permission,
            commands::notifications::open_notification_settings,
            commands::notifications::notify,
            exam_share::exam_share,
            course_reviews::identity,
            course_reviews::course_reviews,
            exam_share::exam_upload_pick_files,
            exam_share::exam_upload_clear_files,
            exam_files::exam_open_file,
            exam_files::exam_retain_file,
            exam_files::exam_save_copy,
            commands::cloud::cloud_lifecycle,
            commands::cloud::cloud_sync_state,
            commands::cloud::set_cloud_sync_provider,
            commands::cloud::sync_cloud_now,
            commands::cloud::set_cloud_sync_automatic,
            commands::cloud::preview_cloud_restore,
            commands::cloud::restore_cloud_version,
            commands::cloud::cloud_credential_sync_state,
            commands::cloud::enable_cloud_credential_sync,
            commands::cloud::change_cloud_credential_sync_password,
            commands::cloud::clear_cloud_credential_sync_password,
            commands::cloud::delete_cloud_credential_sync,
            commands::read_models::schedule_query,
            commands::read_models::finder_query,
            commands::read_models::prepare_finder,
            commands::workspace::mutate_workspace,
            commands::workspace::run_scheduled_task,
            commands::reset::reset_caches,
            commands::reset::reset_caches_preview,
            commands::backup::export_data,
            commands::backup::save_file,
            commands::backup::import_data,
            commands::agent::agent_connection,
        ])
        .setup(|app| {
            #[cfg(target_os = "macos")]
            if let Some(main) = objc2::MainThreadMarker::new() {
                notifications_macos::install(main);
            }
            let app_data_dir = app.path().app_data_dir()?;
            // Takes the data folder's lock first: a second copy of the app,
            // a dev build included, stops here and says why.
            let (data_store, _) = match data::DataStore::initialize_dir(app_data_dir.clone()) {
                Ok(store) => store,
                Err(error) => {
                    log::error!("[data] {error}");
                    native_dialog::fatal(&error.to_string());
                    std::process::exit(1);
                }
            };
            app.manage(data_store);
            let vault = OsSecretVault::new(app.handle().clone());
            app.manage(DesktopCloudService::new(vault.clone()).map_err(std::io::Error::other)?);
            // The demo scene's school accounts live in memory only.
            #[cfg(feature = "demo")]
            let school_auth = SchoolAuthService::demo().map_err(std::io::Error::other)?;
            #[cfg(not(feature = "demo"))]
            let school_auth = SchoolAuthService::with_status_cache(
                vault.clone(),
                app.path().app_data_dir()?.join(secrets::SCHOOL_STATUS_FILE),
            );
            app.manage(std::sync::Arc::new(school_auth));
            app_core::announcements::set_app_version(&app.package_info().version.to_string());
            app.manage(std::sync::Arc::new(app_core::Core::with_events(
                app.state::<data::DataStore>().inner().clone(),
                app.state::<std::sync::Arc<SchoolAuthService>>()
                    .inner()
                    .clone(),
                std::sync::Arc::new(core_ports::DesktopEvents(app.handle().clone())),
            )));
            core_ports::core(app.handle()).attach_owner_check(std::sync::Arc::new(
                owner_check::DeviceOwner(app.handle().clone()),
            ));
            course_reviews::open(app.handle(), vault.clone());
            #[cfg(not(feature = "demo"))]
            exam_share::open(app.handle(), vault);
            let school_controller = tauri::async_runtime::block_on(async {
                let native = school_browser_native::NativeBrowser::new(app.handle().clone())?;
                // Windows reaches the cookie store through the school views.
                core_ports::core(app.handle()).attach_web_cookies(std::sync::Arc::new(
                    school_cookies::DesktopWebCookies::new(
                        app.handle().clone(),
                        #[cfg(windows)]
                        native.clone(),
                    ),
                ));
                let engine =
                    core_ports::core(app.handle()).attach_school_browser(native.clone())?;
                Ok::<_, app_core::school_browser::SchoolBrowserError>(SchoolWebController::new(
                    native, engine,
                ))
            })?;
            app.manage(school_controller);
            let runtime = core_ports::runtime(app.handle());
            runtime.notes.at(lms_files::root(app.handle())?.0);
            // Before the runtime starts syncing: the scene is in place by the
            // first read.
            #[cfg(feature = "demo")]
            if let Err(error) = app_core::demo::seed(
                &core_ports::core(app.handle()),
                &lms_files::root(app.handle())?.0,
            ) {
                log::error!("[demo] {error}");
                native_dialog::fatal(&format!("The demo scene could not be written: {error}"));
                std::process::exit(1);
            }
            let authorized = app
                .state::<DesktopCloudService<OsSecretVault>>()
                .authorized_providers()
                .unwrap_or_default();
            app.manage(
                cloud_sync::CloudSync::new(app_data_dir.join("cloud-sync.sqlite"), &authorized)
                    .map_err(std::io::Error::other)?,
            );
            core_ports::runtime(app.handle())
                .attach_cloud(app.state::<cloud_sync::CloudSync>().0.clone())
                .map_err(std::io::Error::other)?;
            // The MCP listener exists only while Allow local agents is on;
            // Core starts, stops and retries it (`DesktopRuntime::start`).
            app.manage(
                agent_server::AgentAccess::new(app.handle().clone())
                    .map_err(std::io::Error::other)?,
            );
            #[cfg(all(windows, tool = "campus-printer"))]
            plugins::campus_printer::queue::start(app.handle());
            {
                let main_url = app_url();
                // File drops belong to WebKit's page/file inputs, including
                // child school views. No shell listener consumes Tauri drops.
                let window =
                    WebviewWindowBuilder::new(app, "main", main_url).disable_drag_drop_handler();
                #[cfg(target_os = "windows")]
                let window = if window_material().is_some() {
                    window.transparent(true).effects(
                        tauri::window::EffectsBuilder::new()
                            .effect(tauri::window::Effect::Mica)
                            .build(),
                    )
                } else {
                    window
                };
                // The page runs up under a transparent title bar, as in a
                // Mac app with a unified toolbar: each column's header row
                // shares the traffic lights' line (`--titlebar` in the
                // shell's CSS; traffic_lights_macos centres them in it).
                #[cfg(target_os = "macos")]
                let window = window
                    .title_bar_style(tauri::TitleBarStyle::Overlay)
                    .hidden_title(true);
                // Windows has no overlay title bar in Tauri, so the window
                // drops its frame and the page draws the same top row with
                // its own caption buttons (app/WindowControls.tsx). The
                // frameless window keeps its resize edges and shadow.
                #[cfg(target_os = "windows")]
                let window = window.decorations(false).shadow(true);
                window
                    .title("IsctCompanion")
                    .inner_size(1280.0, 820.0)
                    .min_inner_size(860.0, 620.0)
                    .initialization_script(native_bootstrap())
                    .on_permission_request(|webview, kind| {
                        use tauri::webview::{PermissionKind, PermissionResponse};
                        match kind {
                            PermissionKind::Camera => {
                                if require_local_main(&webview).is_err() {
                                    return PermissionResponse::Deny;
                                }
                                PermissionResponse::Default
                            }
                            PermissionKind::Microphone => PermissionResponse::Deny,
                            _ => PermissionResponse::Default,
                        }
                    })
                    .build()?;
                #[cfg(target_os = "macos")]
                if let Some(main) = app.get_window("main") {
                    traffic_lights_macos::place(&main);
                }
            }
            // After the main window exists: the initial focus fact and event
            // delivery both refer to it.
            core_ports::DesktopRuntime::start(app.handle());
            desktop_updates::load_last_install(app.handle());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to build IsctCompanion")
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested { api, code, .. } = &event {
                let runtime = app.state::<core_ports::DesktopRuntime>();
                if !runtime.stopped() {
                    api.prevent_exit();
                    if runtime.begin_exit() {
                        app.state::<DesktopCloudService<OsSecretVault>>().shutdown();
                        #[cfg(all(windows, tool = "campus-printer"))]
                        plugins::campus_printer::queue::stop(app);
                        // Draining owned work can take up to EXIT_TIMEOUT. A
                        // window left on screen meanwhile reads as a frozen
                        // app, most visibly after "Install and quit".
                        // `windows()`: the main window holds child school
                        // views, so it is not a "webview window" to tauri.
                        for window in app.windows().into_values() {
                            let _ = window.hide();
                        }
                        let app = app.clone();
                        let code = code.unwrap_or(0);
                        tauri::async_runtime::spawn(async move {
                            let drained = tokio::time::timeout(core_ports::EXIT_TIMEOUT, async {
                                cloud_sync::CloudSync::changed(&app).await;
                                if let Some(access) = app.try_state::<agent_server::AgentAccess>() {
                                    access.shutdown().await;
                                }
                                app.state::<core_ports::DesktopRuntime>()
                                    .shutdown(&core_ports::core(&app))
                                    .await;
                            })
                            .await;
                            if drained.is_err() {
                                log::error!(
                                    "[shutdown] owned work did not finish within {:?}; exiting",
                                    core_ports::EXIT_TIMEOUT
                                );
                            }
                            let runtime = app.state::<core_ports::DesktopRuntime>();
                            runtime.mark_stopped();
                            desktop_updates::install_on_exit(&app);
                            app.exit(code);
                        });
                    }
                }
            }
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Opened { urls } = &event {
                for url in urls {
                    widgets_macos::opened(app, url);
                }
            }
            // The Dock icon brings back a window closed to the background.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = &event {
                window_close::show_main(app);
            }
            if let tauri::RunEvent::WindowEvent {
                label,
                event: tauri::WindowEvent::Focused(foreground),
                ..
            } = &event
            {
                if label != "main" {
                    return;
                }
                core_ports::core(app).sync_hint(core_ports::lifecycle_hint(*foreground));
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    cloud_sync::CloudSync::changed(&app).await;
                    let _ = app.state::<cloud_sync::CloudSync>().resume(&app).await;
                });
            }
        });
}
