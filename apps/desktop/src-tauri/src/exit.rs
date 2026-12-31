//! Quitting: the work the app owns ends, or its time runs out, before the
//! process does.
use crate::{
    agent_server::AgentAccess,
    cloud::DesktopCloudService,
    cloud_sync::CloudSync,
    core_ports::{self, DesktopRuntime, EXIT_TIMEOUT},
    desktop_updates,
};
use tauri::{AppHandle, ExitRequestApi, Manager};

/// Holds the exit back until the shutdown it starts has ended.
pub(crate) fn requested(app: &AppHandle, api: &ExitRequestApi, code: Option<i32>) {
    let runtime = app.state::<DesktopRuntime>();
    if runtime.stopped() {
        return;
    }
    api.prevent_exit();
    if !runtime.begin_exit() {
        return;
    }
    app.state::<DesktopCloudService>().shutdown();
    #[cfg(all(windows, tool = "campus-printer"))]
    crate::plugins::campus_printer::queue::stop(app);
    // Draining owned work can take up to EXIT_TIMEOUT. A
    // window left on screen meanwhile reads as a frozen
    // app, most visibly after "Install and quit".
    // `windows()`: the main window holds child school
    // views, so it is not a "webview window" to tauri.
    for window in app.windows().into_values() {
        let _ = window.hide();
    }

    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let drained = tokio::time::timeout(EXIT_TIMEOUT, drain(&app)).await;
        if drained.is_err() {
            log::error!(target: "isct_companion_lib", "[shutdown] owned work did not finish within {EXIT_TIMEOUT:?}; exiting");
        }
        app.state::<DesktopRuntime>().mark_stopped();
        desktop_updates::install_on_exit(&app);
        app.exit(code.unwrap_or(0));
    });
}

async fn drain(app: &AppHandle) {
    CloudSync::changed(app).await;
    if let Some(access) = app.try_state::<AgentAccess>() {
        access.shutdown().await;
    }
    app.state::<DesktopRuntime>()
        .shutdown(&core_ports::core(app))
        .await;
}
