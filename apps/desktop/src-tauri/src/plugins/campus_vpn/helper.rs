//! The link to the helper behind app-core's `VpnPort`: one connection for as
//! long as the app runs, opened when Core asks. This file only translates:
//! Core's intents become `vpn_protocol::Command` lines, and the helper's
//! `Event` lines become Core's `HelperFact`s; every decision is Core's. The
//! platform halves (`macos.rs`: a Unix socket, `windows.rs`: a named pipe)
//! connect, and install the helper.
use app_core::vpn::{
    HelperFact, IdleLimits, LoginGuard, TunnelEnd, TunnelFact, VpnError, VpnListener, VpnNotice,
    VpnPort, VpnService, VpnState,
};
use std::{
    io::ErrorKind,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, ToSocketAddrs},
    path::PathBuf,
    sync::{mpsc as std_mpsc, Arc, Mutex},
    time::Duration,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;
use vpn_protocol::{Command, End, Event, SessionCookie, Tunnel, HELPER_REVISION};

#[cfg(target_os = "macos")]
use super::macos as platform;
#[cfg(target_os = "windows")]
use super::windows as platform;
pub(crate) use platform::{run_install, HELPER};

/// Where one install press left the helper.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Install {
    /// Installed or updated; the helper starts on its own.
    Ready,
    /// The person declined the UAC prompt.
    #[cfg(target_os = "windows")]
    Declined,
    /// Registered, and waiting for the person to allow it in the system's
    /// settings, which are open now (Login Items).
    #[cfg(target_os = "macos")]
    NeedsApproval,
    /// The old registration would not go, so a new one cannot take its
    /// place; launchd keeps the old copy's program.
    #[cfg(target_os = "macos")]
    Stuck,
}

/// The helper answers `Hello` at once; one that does not has hung.
const HELLO_WAIT: Duration = Duration::from_secs(10);

/// The link: the command lines of the session that is open or opening.
#[derive(Default)]
pub(crate) struct HelperLink {
    commands: Mutex<Option<mpsc::UnboundedSender<String>>>,
}

impl HelperLink {
    fn send(&self, command: &Command) -> Result<(), VpnError> {
        self.commands
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
            .ok_or(())
            .and_then(|commands| commands.send(command.to_line()).map_err(|_| ()))
            .map_err(|()| VpnError::HelperUnreachable("not connected".into()))
    }
}

impl VpnPort for HelperLink {
    fn open(&self, facts: Arc<dyn Fn(HelperFact) + Send + Sync>) {
        let mut commands = self
            .commands
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if commands
            .as_ref()
            .is_some_and(|commands| !commands.is_closed())
        {
            return;
        }
        let (sender, receiver) = mpsc::unbounded_channel();
        *commands = Some(sender);
        // Facts reach Core in order on a thread of their own, where Core may
        // look names up.
        let (told, telling) = std_mpsc::channel::<HelperFact>();
        std::thread::spawn(move || telling.into_iter().for_each(|fact| facts(fact)));
        tauri::async_runtime::spawn(run(receiver, told));
    }

    fn start_tunnel(&self, cookie: &SessionCookie, idle: IdleLimits) -> Result<(), VpnError> {
        self.send(&Command::Start {
            cookie: cookie.clone(),
            idle,
        })
    }

    fn stop_tunnel(&self) -> Result<(), VpnError> {
        self.send(&Command::Stop)
    }

    fn hold_standby(&self, bypass: &[Ipv4Addr]) -> Result<(), VpnError> {
        self.send(&Command::Standby {
            bypass: bypass.to_vec(),
        })
    }

    fn release_standby(&self) -> Result<(), VpnError> {
        self.send(&Command::Release)
    }

    fn route_publishers(&self, v4: &[Ipv4Addr], v6: &[Ipv6Addr]) -> Result<(), VpnError> {
        self.send(&Command::Routes {
            v4: v4.to_vec(),
            v6: v6.to_vec(),
        })
    }

    fn resolve(&self, name: &str) -> Vec<IpAddr> {
        (name, 443)
            .to_socket_addrs()
            .map(|found| found.map(|address| address.ip()).collect())
            .unwrap_or_default()
    }

    fn close(&self) {
        // The session ends on its command channel closing.
        self.commands
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
    }
}

/// One session, until either side ends it; then Core is told why. The
/// command channel is closed first, so a reopen Core asks for on hearing it
/// finds the link closed.
async fn run(mut commands: mpsc::UnboundedReceiver<String>, facts: std_mpsc::Sender<HelperFact>) {
    let lost = session(&mut commands, &facts).await;
    commands.close();
    drop(commands);
    let _ = facts.send(HelperFact::Lost(lost));
}

async fn session(
    commands: &mut mpsc::UnboundedReceiver<String>,
    facts: &std_mpsc::Sender<HelperFact>,
) -> VpnError {
    let stream = match platform::connect().await {
        Ok(stream) => stream,
        Err(error) => return error,
    };
    let (reader, mut writer) = tokio::io::split(stream);
    let mut lines = BufReader::new(reader).lines();
    let hello = format!("{}\n", Command::Hello.to_line());
    if let Err(error) = writer.write_all(hello.as_bytes()).await {
        return io_error(error);
    }
    let first = match tokio::time::timeout(HELLO_WAIT, lines.next_line()).await {
        Err(_) => return VpnError::Timeout,
        Ok(Err(error)) => return io_error(error),
        Ok(Ok(None)) => return closed(),
        Ok(Ok(Some(line))) => line,
    };
    match serde_json::from_str::<Event>(&first) {
        Ok(Event::Hello {
            revision: HELPER_REVISION,
            program,
            tunnel,
        }) => {
            let _ = facts.send(HelperFact::Attached {
                program: program.map(PathBuf::from),
                tunnel: tunnel_fact(tunnel),
            });
        }
        // Another revision, or a helper from before this protocol answering
        // with its own reply.
        _ => return VpnError::HelperOutdated,
    }
    loop {
        tokio::select! {
            command = commands.recv() => {
                // Only Core closes the channel, on a helper that stopped
                // answering.
                let Some(line) = command else {
                    return VpnError::Timeout;
                };
                let sent = writer.write_all(format!("{line}\n").as_bytes()).await;
                if let Err(error) = sent {
                    return io_error(error);
                }
            }
            line = lines.next_line() => {
                let line = match line {
                    Ok(Some(line)) => line,
                    Ok(None) => return closed(),
                    Err(error) => return io_error(error),
                };
                match serde_json::from_str::<Event>(&line) {
                    Ok(event) => {
                        if let Some(fact) = fact(event) {
                            let _ = facts.send(fact);
                        }
                    }
                    Err(error) => return VpnError::Protocol(error.to_string()),
                }
            }
        }
    }
}

fn closed() -> VpnError {
    VpnError::HelperUnreachable("the helper closed the connection".into())
}

pub(crate) fn io_error(error: std::io::Error) -> VpnError {
    match error.kind() {
        ErrorKind::TimedOut | ErrorKind::WouldBlock => VpnError::Timeout,
        _ => VpnError::HelperUnreachable(error.to_string()),
    }
}

fn fact(event: Event) -> Option<HelperFact> {
    match event {
        Event::Hello { .. } => None,
        Event::Tunnel { tunnel } => Some(HelperFact::Tunnel(tunnel_fact(tunnel))),
        Event::Demand => Some(HelperFact::Demand),
        Event::StandbyFailed { detail } => Some(HelperFact::StandbyFailed(detail)),
    }
}

fn tunnel_fact(tunnel: Tunnel) -> TunnelFact {
    match tunnel {
        Tunnel::Down { end } => TunnelFact::Down(end.map(|end| match end {
            End::Stopped => TunnelEnd::Stopped,
            End::Exited => TunnelEnd::Exited,
            End::Failed { detail } => TunnelEnd::Failed(detail),
            End::Idle => TunnelEnd::Idle,
            End::Unused => TunnelEnd::Unused,
        })),
        Tunnel::Connecting => TunnelFact::Connecting,
        Tunnel::Up { address, expires } => TunnelFact::Up {
            address,
            expires_at: expires.and_then(|at| chrono::DateTime::from_timestamp(at, 0)),
        },
    }
}

/// The service over the helper link. `own_helper` is the helper file this
/// app registers (macOS: the bundled one, which launchd runs in place).
pub(crate) fn service(own_helper: Option<PathBuf>) -> Arc<VpnService> {
    VpnService::new(Arc::new(HelperLink::default()), own_helper)
}

/// What the webview hears without asking: a reminder or an ending Core
/// tells. The page words it in the UI language and shows it as a system
/// notification.
#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct NoticePayload {
    kind: &'static str,
    minutes: Option<i64>,
    code: Option<&'static str>,
}

impl From<VpnNotice> for NoticePayload {
    fn from(notice: VpnNotice) -> Self {
        let plain = |kind| Self {
            kind,
            minutes: None,
            code: None,
        };
        match notice {
            VpnNotice::EndingSoon { minutes } => Self {
                minutes: Some(minutes),
                ..plain("ending")
            },
            VpnNotice::Ended => plain("ended"),
            VpnNotice::Unused => plain("unused"),
            VpnNotice::DemandStopped { code } => Self {
                code: Some(code),
                ..plain("demandStopped")
            },
        }
    }
}

/// Core's side of the shell: every change reaches the main window, and an
/// on-demand sign-in is run when Core asks for one.
struct Tell(tauri::AppHandle);

impl VpnListener for Tell {
    fn changed(&self, state: VpnState, notice: Option<VpnNotice>) {
        use tauri::Emitter;
        let status = super::report(&super::service(&self.0), state);
        if let Err(error) = self.0.emit_to("main", "vpn-status", &status) {
            log::warn!("[vpn] status was not delivered: {error}");
        }
        if let Some(notice) = notice {
            let notice = NoticePayload::from(notice);
            if let Err(error) = self.0.emit_to("main", "vpn-notice", notice) {
                log::warn!("[vpn] notice was not delivered: {error}");
            }
        }
    }

    fn sign_in(&self, login: LoginGuard) {
        let app = self.0.clone();
        tauri::async_runtime::spawn(async move {
            let session = crate::core_ports::core(&app)
                .sessions()
                .campus_vpn_login()
                .await
                .map(|login| login.cookie);
            let service = super::service(&app);
            let _ = tauri::async_runtime::spawn_blocking(move || service.signed_in(login, session))
                .await;
        });
    }
}

/// Hands Core the service and opens the link once at launch: a tunnel may
/// have outlived the app.
pub(crate) fn start(app: &tauri::AppHandle, service: Arc<VpnService>) {
    crate::core_ports::core(app).attach_vpn(service.clone(), Arc::new(Tell(app.clone())));
    tauri::async_runtime::spawn_blocking(move || {
        service.refresh();
    });
}
