//! The desktop app: its modules, the commands its page may call, and `run`.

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

use main_window::require_local_main;
use tauri::Manager;

mod agent_clients;
mod agent_server;
mod agent_token;
mod cloud;
mod cloud_sync;
mod command_error;
mod downloads;
mod exam_files;
mod exam_share;
mod hand_in;
pub(crate) use command_error::{failed, CommandError};
mod commands;
mod desktop_updates;
mod exit;
mod file_share;
#[cfg(target_os = "macos")]
mod file_share_macos;
#[cfg(target_os = "windows")]
mod file_share_windows;
#[cfg(target_os = "macos")]
mod icloud;
mod lms_files;
mod lms_protocol;
mod main_window;
mod native_dialog;
mod native_text;
#[cfg(target_os = "macos")]
mod notifications_macos;
mod plugins;
use tool_matrix as matrix_ocr;
mod core_ports;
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
mod startup;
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
    let _ = app_core::process::diagnostics::initialize();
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
        .register_asynchronous_uri_scheme_protocol("lmsfile", lms_protocol::respond)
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
    let builder = builder
        .menu(main_window::owned_macos_menu)
        .on_menu_event(|app, event| {
            if event.id() == "owned-quit" {
                app.exit(0);
            }
        });
    builder
        .on_window_event(main_window::on_event)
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
            lms_files::open_material,
            lms_files::open_course_file,
            file_share::copy_course_file,
            file_share::share_course_file,
            workspaces::assignment_workspace,
            workspaces::create_assignment_workspace,
            workspaces::open_workspace,
            workspaces::set_workspace_submission,
            workspaces::prepare_workspace_submission,
            workspaces::delete_workspace,
            workspaces::clean_workspaces,
            hand_in::hand_in_limits,
            workspaces::check_hand_in,
            hand_in::pick_hand_in_files,
            hand_in::drop_hand_in_files,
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
            commands::school_auth::delete_credentials,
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
            exam_share::exam_upload_pick_files,
            exam_share::exam_upload_clear_files,
            exam_files::exam_open_file,
            exam_files::exam_retain_file,
            exam_files::exam_save_copy,
            commands::cloud::cloud_state,
            commands::cloud::set_cloud_enabled,
            commands::cloud::sync_cloud,
            commands::cloud::set_cloud_automatic,
            commands::cloud::preview_cloud_restore,
            commands::cloud::restore_cloud,
            commands::cloud::credential_backup_state,
            commands::cloud::enable_credential_backup,
            commands::cloud::change_credential_backup_password,
            commands::cloud::disable_credential_backup,
            commands::cloud::delete_credential_backup,
            commands::read_models::schedule_query,
            commands::read_models::finder_query,
            commands::read_models::prepare_finder,
            commands::read_models::course_syllabus,
            commands::workspace::commit,
            commands::reset::reset,
            commands::reset::reset_preview,
            commands::backup::export_backup,
            commands::backup::save_file,
            commands::backup::import_backup,
            commands::agent::agent_connection,
            commands::agent::agent_clients,
            commands::agent::install_agent_client,
            commands::agent::remove_agent_client,
        ])
        .setup(startup::open)
        .build(tauri::generate_context!())
        .expect("failed to build IsctCompanion")
        .run(on_run_event);
}

fn on_run_event(app: &tauri::AppHandle, event: tauri::RunEvent) {
    match event {
        tauri::RunEvent::ExitRequested { api, code, .. } => exit::requested(app, &api, code),
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Opened { urls } => {
            for url in &urls {
                widgets_macos::opened(app, url);
            }
        }
        // The Dock icon brings back a window closed to the background.
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Reopen { .. } => window_close::show_main(app),
        tauri::RunEvent::WindowEvent {
            label,
            event: tauri::WindowEvent::Focused(foreground),
            ..
        } if label == "main" => {
            core_ports::core(app).sync_hint(core_ports::lifecycle_hint(foreground));
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                cloud_sync::CloudSync::changed(&app).await;
                let _ = app.state::<cloud_sync::CloudSync>().resume(&app).await;
            });
        }
        _ => {}
    }
}
