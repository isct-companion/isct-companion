//! Desktop adapters. Domain services and their task lifetime belong to Core.
use crate::presentation;
use app_core::{
    events::CoreEvent,
    ports::{EventError, EventSink, ScheduledExporter},
    process::{CoreRuntime, RuntimeTasks},
    store::BackupError,
    sync::Hint,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use tauri::{AppHandle, Emitter, Manager};

pub(crate) struct DesktopEvents(pub(crate) AppHandle);
impl EventSink for DesktopEvents {
    fn emit(&self, event: CoreEvent) -> Result<(), EventError> {
        match event {
            // The desktop's timer reads directives in Rust (`deadline_timer`);
            // the webview has no use for them.
            CoreEvent::WakeDirective(_) => return Ok(()),
            CoreEvent::AppUpdate(update) => {
                crate::desktop_updates::found(&self.0, update);
                return Ok(());
            }
            CoreEvent::Present(presentation) => {
                presentation::show(&self.0, Box::new(|_| Ok(presentation)));
                return Ok(());
            }
            _ => {}
        }
        let name = event.name();
        self.0
            .emit_to("main", name, event.payload())
            .map_err(|error| {
                log::error!("[events] {name} was not delivered: {error}");
                EventError::Delivery(error.to_string())
            })
    }
}

struct DesktopExport(AppHandle);
impl ScheduledExporter for DesktopExport {
    fn export(&self) -> Result<(), BackupError> {
        let data = self
            .0
            .path()
            .app_data_dir()
            .map_err(std::io::Error::other)?;
        crate::commands::backup::service(&self.0)
            .write_scheduled(&data.join("scheduled-exports"))
            .map(|_| ())
    }
}

pub(crate) fn core(app: &AppHandle) -> Arc<app_core::Core> {
    app.state::<Arc<app_core::Core>>().inner().clone()
}
pub(crate) fn runtime(app: &AppHandle) -> Arc<CoreRuntime> {
    core(app).runtime.clone()
}

/// Desktop foreground follows main-window focus.
pub(crate) fn lifecycle_hint(focused: bool) -> Hint {
    if focused {
        Hint::Foreground
    } else {
        Hint::Background
    }
}

/// Bound on draining owned work at exit. Drains are normally bounded by
/// their own timeouts; this guarantees the app can always quit.
pub(crate) const EXIT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

#[derive(Default)]
pub(crate) struct DesktopRuntime {
    tasks: RuntimeTasks,
    exiting: AtomicBool,
    stopped: AtomicBool,
    /// The system woke: the timer reads the wall clock again, since the
    /// monotonic clock its sleep runs on stood still meanwhile.
    woke: Arc<tokio::sync::Notify>,
}

impl DesktopRuntime {
    pub(crate) fn start(app: &AppHandle) {
        let focused = app
            .get_webview_window("main")
            .and_then(|window| window.is_focused().ok())
            == Some(true);
        let core = core(app);
        core.sync_hint(lifecycle_hint(focused));
        // Core's duties keep these ports until it shuts down.
        core.attach_ports(app_core::ports::PlatformPorts {
            exporter: Some(Arc::new(DesktopExport(app.clone()))),
            notifications: Some(Arc::new(
                crate::commands::notifications::DesktopNotifications(app.clone()),
            )),
            cloud: Some(crate::cloud_sync::services(app)),
        });
        // The MCP listener exists only while Allow local agents is on; Core
        // starts, stops and retries it.
        core.attach_agent_listener(Arc::new(crate::agent_server::AgentListenerPort(
            app.clone(),
        )));
        #[cfg(target_os = "macos")]
        if app.path().resource_dir().is_ok_and(|path| {
            path.parent().is_some_and(|contents| {
                contents.join("PlugIns/IsctWidgetsExtension.appex").is_dir()
            })
        }) {
            match crate::widgets_macos::MacWidgets::open() {
                Ok(port) => core.attach_widgets(Arc::new(port), false),
                Err(error) => log::error!("[widgets] {error}"),
            }
        }
        crate::desktop_updates::start(app, &core);
        crate::system_events::start(app);
        let runtime = app.state::<Self>();
        let tasks = runtime.tasks.clone();
        let woke = runtime.woke.clone();
        // Setup is called on the UI thread; enter Tauri's shared Tokio runtime
        // before registering the owned timer.
        tauri::async_runtime::block_on(async move {
            if let Err(error) = core.start(&tokio::runtime::Handle::current()) {
                log::error!("[events] sync snapshot forwarding did not start: {error}");
            }
            let timer_tasks = tasks.clone();
            tasks.spawn(deadline_timer(core, timer_tasks, woke));
        });
    }

    pub(crate) fn rearm(&self) {
        self.woke.notify_one();
    }

    /// The app's own tasks; quitting waits for them.
    pub(crate) fn tasks(&self) -> RuntimeTasks {
        self.tasks.clone()
    }

    #[cfg(any(tool = "campus-wifi", tool = "campus-vpn"))]
    pub(crate) async fn closed(&self) {
        self.tasks.closed().await;
    }

    pub(crate) fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }
    pub(crate) fn begin_exit(&self) -> bool {
        !self.exiting.swap(true, Ordering::AcqRel)
    }

    pub(crate) async fn shutdown(&self, core: &app_core::Core) {
        self.tasks.close();
        core.shutdown().await;
        self.tasks.wait().await;
    }

    /// Allows the next exit request through, drained or not.
    pub(crate) fn mark_stopped(&self) {
        self.stopped.store(true, Ordering::Release);
    }
}

/// Recompute the remaining wall-clock delay after system wake.
async fn deadline_timer(
    core: Arc<app_core::Core>,
    tasks: RuntimeTasks,
    woke: Arc<tokio::sync::Notify>,
) {
    let mut directives = core.wake_directives();
    let mut reported = None;
    loop {
        let directive = directives.borrow_and_update().clone();
        let wait = directive
            .at
            .filter(|_| reported != Some(directive.revision))
            .map(app_core::process::clock::until);
        let sleep = async {
            match wait {
                Some(wait) => tokio::time::sleep(wait).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            _ = tasks.closed() => break,
            changed = directives.changed() => {
                if changed.is_err() {
                    break;
                }
            }
            () = woke.notified() => {}
            () = sleep => {
                if core.deadline_reached(directive.revision) {
                    reported = Some(directive.revision);
                }
            }
        }
    }
}
