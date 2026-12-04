//! One app connection: the app opens it with `Command::Hello` and keeps it
//! for as long as it runs. Commands are applied in the order they arrive;
//! events go out as they happen. The connection closing (end of file, or a
//! broken pipe on Windows) is the app having gone, whether it quit or
//! crashed, and takes its standby with it.

use super::{own_program, start, stop, Config, State};
use crate::{log, ondemand, publisher_routes};
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;
use vpn_protocol::{Command, End, Event, HELPER_REVISION};

static SESSIONS: AtomicU64 = AtomicU64::new(0);

pub(crate) async fn serve(
    cfg: Config,
    state: State,
    reader: impl AsyncRead + Unpin,
    mut writer: impl AsyncWrite + Unpin + Send + 'static,
) {
    let mut lines = BufReader::new(reader).lines();
    match lines.next_line().await {
        Ok(Some(line)) if matches!(Command::from_line(&line), Ok(Command::Hello)) => {}
        // Never the line itself: an app from before this protocol opens with
        // its start, the session cookie in it.
        Ok(Some(_)) => return log(&cfg, "refused a connection that did not open with hello"),
        _ => return,
    }
    let session = SESSIONS.fetch_add(1, Ordering::SeqCst) + 1;
    let (events, mut outbox) = mpsc::unbounded_channel();
    {
        // Under the lock, so no change slips between the hello and the
        // first event.
        let mut inner = state.lock();
        let _ = events.send(Event::Hello {
            revision: HELPER_REVISION,
            program: own_program(),
            tunnel: inner.report(),
        });
        inner.sessions.push((session, events.clone()));
    }
    let writing = tokio::spawn(async move {
        while let Some(event) = outbox.recv().await {
            let line = format!("{}\n", event.to_line());
            if writer.write_all(line.as_bytes()).await.is_err() || writer.flush().await.is_err() {
                break;
            }
        }
    });
    while let Ok(Some(line)) = lines.next_line().await {
        let command = match Command::from_line(&line) {
            Ok(command) => command,
            // serde's message may quote the line, and a start carries the
            // session cookie.
            Err(_) => {
                log(&cfg, "closed a session on a command it could not read");
                break;
            }
        };
        let (cfg, state) = (cfg.clone(), state.clone());
        match command {
            Command::Hello => {}
            Command::Start { cookie, idle } => {
                let _ =
                    tokio::task::spawn_blocking(move || start(&cfg, &state, &cookie, idle)).await;
            }
            Command::Stop => {
                let _ = tokio::task::spawn_blocking(move || stop(&cfg, &state, End::Stopped)).await;
            }
            Command::Standby { bypass } => {
                ondemand::hold(&cfg, &state, session, bypass, events.clone());
            }
            Command::Release => ondemand::release(session),
            Command::Routes { v4, v6 } => {
                let _ = tokio::task::spawn_blocking(move || {
                    publisher_routes::set(&cfg, &state, v4, v6)
                })
                .await;
            }
        }
    }
    ondemand::release(session);
    state.lock().sessions.retain(|(id, _)| *id != session);
    writing.abort();
}
