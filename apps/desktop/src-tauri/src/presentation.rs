//! Brings the app forward at a place Core, or something outside the window,
//! asks for. A place asked for before the page listens waits for it.
use app_core::{presentation::Presentation, Core};
use std::sync::{Mutex, MutexGuard, PoisonError};
use tauri::{AppHandle, Emitter, Manager};

/// Answers what to show once the page can show it: where a widget leads
/// depends on the data then.
pub(crate) type Wanted = Box<dyn FnOnce(&Core) -> Result<Presentation, crate::CommandError> + Send>;

async fn resolve(app: &AppHandle, wanted: Wanted) -> Result<Presentation, crate::CommandError> {
    let core = crate::core_ports::core(app);
    crate::run_read_command(move || wanted(&core)).await
}

#[derive(Default)]
pub(crate) struct Waiting(Mutex<State>);

#[derive(Default)]
struct State {
    ready: bool,
    /// The newest place replaces one nobody has seen yet.
    wanted: Option<Wanted>,
}

impl Waiting {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub(crate) fn show(app: &AppHandle, wanted: Wanted) {
    crate::window_close::show_main(app);
    {
        let waiting = app.state::<Waiting>();
        let mut state = waiting.state();
        if !state.ready {
            state.wanted = Some(wanted);
            return;
        }
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let shown = match resolve(&app, wanted).await {
            Ok(presentation) => app
                .emit_to("main", "present", presentation)
                .map_err(|error| error.to_string()),
            Err(error) => Err(format!("{error:?}")),
        };
        if let Err(error) = shown {
            log::error!("[present] nothing was shown: {error}");
        }
    });
}

/// The page listens from now on; what waited for it.
#[tauri::command]
pub(crate) async fn present_ready(
    webview: tauri::Webview,
    app: AppHandle,
) -> Result<Option<Presentation>, crate::CommandError> {
    crate::require_local_main(&webview)?;
    let wanted = {
        let waiting = app.state::<Waiting>();
        let mut state = waiting.state();
        state.ready = true;
        state.wanted.take()
    };
    match wanted {
        Some(wanted) => resolve(&app, wanted).await.map(Some),
        None => Ok(None),
    }
}
