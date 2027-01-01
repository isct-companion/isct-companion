//! The app's own window: how it is built and what its page is told, its menu
//! and events, and which callers count as its page.
#[cfg(target_os = "macos")]
use crate::traffic_lights_macos;
use crate::{commands, failed, plugins, window_close, CommandError};
use app_core::error::ErrorCode;
use tauri::{
    webview::{PermissionKind, PermissionResponse},
    Manager, Webview, WebviewUrl, WebviewWindowBuilder, Window, WindowEvent,
};

/// The operating system and tools this binary was compiled for, so the UI
/// never sniffs user agents.
/// The window material is decided here too, once, before the page loads.
fn native_bootstrap() -> String {
    format!(
        "Object.defineProperty(window,'__ISCT_COMPANION_NATIVE_OS__',{{value:'{}',writable:false,configurable:false}});\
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
        app_core::process::clock::offset().num_milliseconds()
    )
}

#[cfg(not(feature = "demo"))]
fn demo_clock() -> &'static str {
    ""
}

/// The system material drawn behind the transparent page, which then keeps
/// only its content opaque (styles.scss `[data-window-material]`).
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

pub(crate) fn require_local_main(webview: &Webview) -> Result<(), CommandError> {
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
fn require_bundled_origin(webview: &Webview) -> Result<(), CommandError> {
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

pub(crate) fn open(app: &tauri::App) -> tauri::Result<()> {
    let window = WebviewWindowBuilder::new(app, "main", app_url());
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
        .on_permission_request(|webview, kind| match kind {
            PermissionKind::Camera if require_local_main(&webview).is_ok() => {
                PermissionResponse::Default
            }
            PermissionKind::Camera | PermissionKind::Microphone => PermissionResponse::Deny,
            _ => PermissionResponse::Default,
        })
        .build()?;
    #[cfg(target_os = "macos")]
    if let Some(main) = app.get_window("main") {
        traffic_lights_macos::place(&main);
    }
    Ok(())
}

pub(crate) fn on_event(window: &Window, event: &WindowEvent) {
    if let WindowEvent::CloseRequested { api, .. } = event {
        window_close::close_requested(window, api);
    }
    if matches!(event, WindowEvent::Resized(_))
        && window.label() == "main"
        && window.is_minimized().unwrap_or(false)
    {
        commands::saved_secrets::hide(window.app_handle());
    }
    // AppKit lays the title bar out again on these.
    #[cfg(target_os = "macos")]
    if matches!(
        event,
        WindowEvent::Resized(_) | WindowEvent::Focused(_) | WindowEvent::ScaleFactorChanged { .. }
    ) && window.label() == "main"
    {
        traffic_lights_macos::place(window);
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn owned_macos_menu(
    app: &tauri::AppHandle,
) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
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
    app_menu.append(&MenuItem::with_id(app, "owned-quit", label, true, Some("CmdOrCtrl+Q"))?)?;
    Ok(menu)
}
