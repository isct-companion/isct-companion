use crate::{coded, CommandError};
use crate::{
    kyomu_guide,
    lifecycle::SchoolSite,
    require_local_main,
    school_web::{SchoolWebController, SchoolWebPolicy, SchoolWebResult, WebBounds},
};
use app_core::school_browser::{SchoolPageCustomization, SchoolWebEntry, SchoolWebPage};
use tauri_plugin_opener::OpenerExt;

/// Explicit user browsing preserves the full web address, including search
/// state. Core automation uses its separate official-origin sanitizer.
pub(crate) fn external_url(raw: &str) -> Option<String> {
    app_core::school_browser::browsing_url(raw)
}

#[tauri::command]
pub(crate) fn resolve_school_url(
    webview: tauri::Webview,
    url: String,
    site: SchoolSite,
) -> Result<app_core::school_browser::SchoolWebTarget, CommandError> {
    require_local_main(&webview)?;
    app_core::school_browser::browsing_target(&url, site).map_err(coded)
}

#[tauri::command]
pub(crate) fn open_external(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    url: String,
) -> Result<(), CommandError> {
    require_local_main(&webview)?;
    let safe = external_url(&url).ok_or_else(|| "This link cannot be opened.".to_string())?;
    Ok(app
        .opener()
        .open_url(safe, None::<&str>)
        .map_err(|_| "external URL could not be opened".to_string())?)
}

#[tauri::command]
pub(crate) fn configure_school_web_policy(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    controller: tauri::State<'_, SchoolWebController>,
    policy: SchoolWebPolicy,
) -> Result<bool, CommandError> {
    require_local_main(&webview)?;
    Ok(controller.configure(&app, policy)?)
}

/// Shows `site`'s view for `surface`, the app page presenting it, entering
/// as `entry` says (Core decides what that means for the view).
#[tauri::command]
// Tauri supplies the caller and services; the other fields are the Web tab's presentation.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn open_school_site(
    webview: tauri::Webview,
    controller: tauri::State<'_, SchoolWebController>,
    site: SchoolSite,
    css: String,
    js: String,
    bounds: Option<WebBounds>,
    surface: String,
    entry: SchoolWebEntry,
) -> Result<SchoolWebResult, CommandError> {
    require_local_main(&webview)?;
    controller
        .open(
            site,
            SchoolPageCustomization {
                css,
                javascript: js,
            },
            bounds,
            &surface,
            entry,
            #[cfg(feature = "dev-web-diagnostics")]
            None,
        )
        .await
}

/// Presents the exact pending route delivered by the development MCP.
#[cfg(feature = "dev-web-diagnostics")]
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn present_school_web_open(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    controller: tauri::State<'_, SchoolWebController>,
    site: SchoolSite,
    css: String,
    js: String,
    bounds: Option<WebBounds>,
    surface: String,
    entry: SchoolWebEntry,
    agent_operation_id: u64,
) -> Result<SchoolWebResult, CommandError> {
    require_local_main(&webview)?;
    let _presentation = controller.agent_presentation.lock().await;
    agent_web_enabled(&app, &controller)?;
    let SchoolWebEntry::Go { url } = &entry else {
        return Err("A foreground web request must open its own target.".into());
    };
    controller
        .engine
        .claim_open(agent_operation_id, site, url)
        .map_err(coded)?;
    let result = controller
        .open(
            site,
            SchoolPageCustomization {
                css,
                javascript: js,
            },
            bounds,
            &surface,
            entry,
            Some(agent_operation_id),
        )
        .await;
    if result.is_err() {
        controller.engine.presentation_failed(agent_operation_id);
    }
    result
}

#[cfg(feature = "dev-web-diagnostics")]
fn agent_web_enabled(
    app: &tauri::AppHandle,
    controller: &SchoolWebController,
) -> Result<(), CommandError> {
    if !crate::core_ports::core(app)
        .store
        .agent_access_enabled()
        .map_err(coded)?
    {
        controller.engine.cancel_pending_open();
        return Err(coded(app_core::agent::AgentError::Disabled));
    }
    Ok(())
}

/// The foreground listener subscribes first, then reads this slot so a startup open survives.
#[cfg(feature = "dev-web-diagnostics")]
#[tauri::command]
pub(crate) fn pending_school_web_open(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    controller: tauri::State<'_, SchoolWebController>,
) -> Result<Option<app_core::school_browser::PendingSchoolOpen>, CommandError> {
    require_local_main(&webview)?;
    let pending = controller.engine.pending_open();
    if pending.is_some() {
        agent_web_enabled(&app, &controller)?;
    }
    Ok(pending)
}

#[cfg(feature = "dev-web-diagnostics")]
#[tauri::command]
pub(crate) fn abandon_school_web_open(
    webview: tauri::Webview,
    controller: tauri::State<'_, SchoolWebController>,
    operation_id: u64,
    failed: bool,
) -> Result<(), CommandError> {
    require_local_main(&webview)?;
    controller.engine.abandon_pending_open(operation_id, failed);
    Ok(())
}

/// The page the person sees of `site`. A surface reads it once its
/// `school-web-page` listener is registered and keeps the higher revision.
#[tauri::command]
pub(crate) fn school_web_page(
    webview: tauri::Webview,
    controller: tauri::State<'_, SchoolWebController>,
    site: SchoolSite,
) -> Result<SchoolWebPage, CommandError> {
    require_local_main(&webview)?;
    Ok(controller.engine.page(site))
}

#[tauri::command]
pub(crate) fn school_otp_intent(
    webview: tauri::Webview,
    controller: tauri::State<'_, SchoolWebController>,
    id: u64,
    intent: app_core::school_browser::SchoolOtpIntent,
) -> Result<bool, CommandError> {
    require_local_main(&webview)?;
    controller
        .engine
        .school_otp_intent(id, intent)
        .map_err(coded)
}

#[tauri::command]
pub(crate) fn set_school_web_bounds(
    webview: tauri::Webview,
    controller: tauri::State<'_, SchoolWebController>,
    bounds: WebBounds,
) -> Result<bool, CommandError> {
    require_local_main(&webview)?;
    Ok(controller.set_bounds(bounds)?)
}

#[tauri::command]
pub(crate) fn hide_school_web(
    webview: tauri::Webview,
    controller: tauri::State<'_, SchoolWebController>,
) -> Result<bool, CommandError> {
    if let Err(error) = require_local_main(&webview) {
        log::error!("hide_school_web rejected for {}: {error}", webview.label());
        return Err(error);
    }
    Ok(controller.hide_all()?)
}

#[tauri::command]
pub(crate) fn reload_school_web(
    webview: tauri::Webview,
    controller: tauri::State<'_, SchoolWebController>,
    site: SchoolSite,
) -> Result<bool, CommandError> {
    require_local_main(&webview)?;
    controller.engine.reload(site).map_err(coded)
}

/// The person's "Cancel, I'll sign in myself" while Core signs the school
/// view in.
#[tauri::command]
pub(crate) fn cancel_school_web_sign_in(
    webview: tauri::Webview,
    controller: tauri::State<'_, SchoolWebController>,
    site: SchoolSite,
) -> Result<bool, CommandError> {
    require_local_main(&webview)?;
    controller.engine.cancel_sign_in(site).map_err(coded)
}

#[tauri::command]
pub(crate) fn navigate_school_web(
    webview: tauri::Webview,
    controller: tauri::State<'_, SchoolWebController>,
    site: SchoolSite,
    url: String,
) -> Result<bool, CommandError> {
    require_local_main(&webview)?;
    controller.engine.navigate(site, &url).map_err(coded)
}

/// The app's Back for the school view (or the popup in front of it), through
/// the engine's history; Core keeps it from resending a form.
#[tauri::command]
pub(crate) fn school_web_back(
    webview: tauri::Webview,
    controller: tauri::State<'_, SchoolWebController>,
    site: SchoolSite,
) -> Result<bool, CommandError> {
    require_local_main(&webview)?;
    controller.engine.back(site).map_err(coded)
}

/// The app's Forward, the counterpart of Back.
#[tauri::command]
pub(crate) fn school_web_forward(
    webview: tauri::Webview,
    controller: tauri::State<'_, SchoolWebController>,
    site: SchoolSite,
) -> Result<bool, CommandError> {
    require_local_main(&webview)?;
    controller.engine.forward(site).map_err(coded)
}

/// Closes the popup in front of the school view.
#[tauri::command]
pub(crate) fn close_school_web_popup(
    webview: tauri::Webview,
    controller: tauri::State<'_, SchoolWebController>,
    site: SchoolSite,
) -> Result<bool, CommandError> {
    require_local_main(&webview)?;
    Ok(controller.close_popup(site)?)
}

#[tauri::command]
pub(crate) fn set_school_web_zoom(
    webview: tauri::Webview,
    controller: tauri::State<'_, SchoolWebController>,
    site: SchoolSite,
    scale: f64,
) -> Result<bool, CommandError> {
    require_local_main(&webview)?;
    Ok(controller.set_zoom(site, scale)?)
}

#[tauri::command]
pub(crate) fn set_kyomu_guide(
    webview: tauri::Webview,
    controller: tauri::State<'_, SchoolWebController>,
    items: Vec<kyomu_guide::GuideItem>,
) -> Result<bool, CommandError> {
    require_local_main(&webview)?;
    controller.engine.set_guide(items).map_err(coded)
}

#[cfg(test)]
#[path = "../tests/commands__school__external_url_tests.rs"]
mod external_url_tests;
