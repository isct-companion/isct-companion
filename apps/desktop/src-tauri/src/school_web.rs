//! Desktop resident school views: the pages the person opens. Signing in is
//! Core's, over its own HTTP sessions; the views only receive the identity
//! cookies Core writes (`school_cookies`).
use crate::school_browser_native::ViewCallbacks;
pub(crate) use crate::school_browser_native::{
    SchoolWebController, SchoolWebPolicy, SchoolWebResult, WebBounds,
};
use app_core::ports::BrowserId;
#[cfg(target_os = "macos")]
use tauri::webview::PageLoadEvent;
use tauri::webview::WebviewBuilder;
use tauri::{AppHandle, Manager, Position, Size, WebviewUrl};
use url::Url;
pub(crate) type NativeWebview = tauri::Webview;

/// The units the shell measures a pane in (`school-web-bounds.ts`): physical
/// pixels of the client area on Windows, where WebView2's CSS pixel need not
/// be the window's logical pixel.
#[cfg(target_os = "windows")]
fn placement(_window: &tauri::Window, bounds: &WebBounds) -> Result<(Position, Size), String> {
    Ok((
        tauri::PhysicalPosition::new(bounds.x.round() as i32, bounds.y.round() as i32).into(),
        tauri::PhysicalSize::new(bounds.width.round() as u32, bounds.height.round() as u32).into(),
    ))
}

/// On macOS the shell measures logical points from the top of the content,
/// while a child view is placed from the top of the window frame, title bar
/// included. The title bar's height is the window's own (it differs between
/// macOS releases and is zero in full screen), so it is read here rather than
/// assumed by the page.
#[cfg(target_os = "macos")]
fn placement(window: &tauri::Window, bounds: &WebBounds) -> Result<(Position, Size), String> {
    let unreadable = |_| "The window's title bar could not be measured.".to_string();
    let scale = window.scale_factor().map_err(unreadable)?;
    let outer = window.outer_size().map_err(unreadable)?;
    let inner = window.inner_size().map_err(unreadable)?;
    let title_bar = f64::from(outer.height.saturating_sub(inner.height)) / scale;
    Ok((
        tauri::LogicalPosition::new(bounds.x, bounds.y + title_bar).into(),
        tauri::LogicalSize::new(bounds.width, bounds.height).into(),
    ))
}

pub(crate) fn apply_bounds(webview: &NativeWebview, bounds: WebBounds) -> Result<(), String> {
    let bounds = bounds.sanitized();
    let (position, size) = placement(&webview.window(), &bounds)?;
    webview
        .set_position(position)
        .and_then(|_| webview.set_size(size))
        .map_err(|_| "School view bounds could not be updated.".to_string())
}

/// The browser profile every school webview uses: one cookie store, so the
/// identity Core writes reaches every school view. A view `apart` has a store
/// of its own in memory instead, named after it: InPrivate views of one data
/// directory share one store until the last of them closes, and each
/// account's sign-in needs its own.
#[cfg(target_os = "windows")]
pub(crate) fn school_profile<R: tauri::Runtime>(
    app: &AppHandle<R>,
    builder: WebviewBuilder<R>,
    apart: Option<&str>,
) -> Result<WebviewBuilder<R>, String> {
    // A school page takes dropped files itself; only the app's own page leaves
    // them to the shell (`hand_in`).
    let builder = builder.disable_drag_drop_handler();
    // Views sharing a data directory share one WebView2 environment and must
    // pass identical arguments; the switch keeps the features wry disables by
    // default.
    Ok(builder
        .incognito(apart.is_some())
        .data_directory(
            app.path()
                .app_data_dir()
                .map_err(|_| "School web data path is unavailable.")?
                .join(apart.map_or_else(
                    || "shared-webview-data".into(),
                    |name| std::path::Path::new("sign-in-webview-data").join(name),
                )),
        )
        .additional_browser_args("--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection"))
}

/// The browser profile every school webview uses: one cookie store, so the
/// identity Core writes reaches every school view, or for a view `apart` a
/// store of its own in memory. Popups take their view's from WebKit.
#[cfg(target_os = "macos")]
fn school_profile<R: tauri::Runtime>(
    mtm: objc2::MainThreadMarker,
    builder: WebviewBuilder<R>,
    apart: bool,
) -> WebviewBuilder<R> {
    // Every view in this window leaves OS file drops to the browser's native
    // upload handling.
    builder
        .disable_drag_drop_handler()
        .with_webview_configuration(crate::school_webkit::configuration(mtm, apart))
}

/// Steps a view through the engine's own history.
pub(crate) fn go(webview: &NativeWebview, back: bool) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        use crate::school_webkit::Command;
        let command = if back {
            Command::GoBack
        } else {
            Command::GoForward
        };
        webview
            .with_webview(move |platform| {
                // SAFETY: `inner()` is this view's live WKWebView, and
                // `with_webview` invokes this closure on the main thread.
                unsafe { crate::school_webkit::command(platform.inner(), command) }
            })
            .map_err(|error| error.to_string())
    }
    #[cfg(windows)]
    webview
        .with_webview(move |platform| crate::school_webview2::step(&platform.controller(), back))
        .map_err(|error| error.to_string())
}

/// A resident school view. School pages get no script of the app's: only
/// Core's own page scripts, which Core evaluates itself, and the sites'
/// looks Core sent (`set_look`). The platform host decides navigation and
/// windows (`school_webkit/mod.rs`, `school_webview2/mod.rs`). A macOS view
/// loads `start` as it is built, so it is built with the looks of now, from
/// its first document. One `apart` keeps a store of its own in memory
/// (`Browser::ensure_isolated`), which goes with it.
pub(crate) fn create_webview(
    app: &AppHandle,
    id: BrowserId,
    start: Url,
    callbacks: ViewCallbacks,
    apart: bool,
    #[cfg(target_os = "macos")] look: &[String],
) -> Result<NativeWebview, String> {
    let main = app
        .get_window("main")
        .ok_or("Main window is unavailable.")?;
    let label = id.site.webview_label();
    let apart = apart.then_some(label);
    let label = match apart {
        Some(label) => format!("{label}-sign-in-{}", id.generation),
        None => label.to_owned(),
    };
    let builder = WebviewBuilder::new(&label, WebviewUrl::External(start))
        .on_download(move |_, event| (callbacks.download)(event));
    #[cfg(target_os = "macos")]
    let builder = look
        .iter()
        .fold(builder, |builder, script| builder.initialization_script(script));
    #[cfg(target_os = "macos")]
    let builder = builder.on_page_load(move |_, payload| {
        if payload.event() == PageLoadEvent::Finished {
            (callbacks.loaded)(payload.url().as_str());
        }
    });
    #[cfg(windows)]
    let builder =
        crate::school_webview2::decided_by_host(school_profile(app, builder, apart)?, &label);
    let bounds = WebBounds {
        x: 0.,
        y: 0.,
        width: 1.,
        height: 1.,
    };
    let (position, size) = placement(&main, &bounds)?;
    // WebKit's configuration is made and used on the main thread.
    #[cfg(target_os = "macos")]
    {
        let apart = apart.is_some();
        let (done, built) = std::sync::mpsc::channel();
        app.run_on_main_thread(move || {
            let view = objc2::MainThreadMarker::new()
                .ok_or_else(|| "A school view is built on the main thread.".to_string())
                .and_then(|mtm| {
                    main.add_child(school_profile(mtm, builder, apart), position, size)
                        .map_err(|error| error.to_string())
                });
            let _ = done.send(view);
        })
        .map_err(|error| error.to_string())?;
        built
            .recv()
            .map_err(|_| "The school view could not be built.".to_string())?
    }
    #[cfg(windows)]
    main.add_child(builder, position, size)
        .map_err(|error| error.to_string())
}
