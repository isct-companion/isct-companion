//! Sets up the AI assistants on this computer to use the local MCP server
//! (`approach/mcp-client-setup`): each keeps its servers in its own place, so
//! the person installs with one click instead of pasting a configuration.
//! Only the server's own entry is written; everything else in a file stays as
//! it is, and a file that cannot be read is left alone.

mod bundle;
mod config;

use crate::{agent_server::ConnectionInfo, command_error::failed, CommandError};
use app_core::{
    error::ErrorCode,
    process::{durable_replace, failure_text},
};
use serde::{Deserialize, Serialize};
use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
    process::Output,
    time::Duration,
};
use tauri::Manager;
use tauri_plugin_opener::OpenerExt;
use tokio::process::Command;

/// The server's name in every client. A development build has its own, so
/// trying it never replaces the installed app's entry.
const SERVER: &str = if cfg!(isolated_dev) {
    "isct-companion-dev"
} else {
    "isct-companion"
};

const PATIENCE: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum AgentClient {
    ClaudeCode,
    /// The Codex command line, the ChatGPT app and the IDE extension share
    /// one configuration.
    Codex,
    ClaudeDesktop,
    Cursor,
}

impl AgentClient {
    /// Claude Desktop takes an extension out only in its own settings.
    fn removable(self) -> bool {
        self != Self::ClaudeDesktop
    }
}

/// An assistant found on this computer.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct AgentClientStatus {
    client: AgentClient,
    /// It has the server, at today's address and token.
    installed: bool,
    removable: bool,
}

pub(crate) struct AgentClients {
    app: tauri::AppHandle,
    home: PathBuf,
    connection: ConnectionInfo,
    token_path: PathBuf,
}

impl AgentClients {
    pub(crate) fn new(
        app: tauri::AppHandle,
        connection: ConnectionInfo,
        token_path: PathBuf,
    ) -> Result<Self, CommandError> {
        let home = app
            .path()
            .home_dir()
            .map_err(failed(ErrorCode::Unavailable))?;
        Ok(Self {
            app,
            home,
            connection,
            token_path,
        })
    }

    /// The assistants on this computer, in the order Settings lists them.
    pub(crate) async fn list(&self) -> Vec<AgentClientStatus> {
        let mut found = Vec::new();
        if run_claude(&["--version"]).await.is_ok() {
            found.push((AgentClient::ClaudeCode, self.claude_code_has_it()));
        }
        if self.codex_folder().is_dir() {
            let text = read(&self.codex_folder().join("config.toml"));
            let installed = text.is_ok_and(|text| config::codex_has(&text, &self.connection));
            found.push((AgentClient::Codex, installed));
        }
        if bundle::claude_desktop().is_some() {
            found.push((AgentClient::ClaudeDesktop, bundle::installed(&self.app)));
        }
        if self.cursor_folder().is_dir() {
            let text = read(&self.cursor_folder().join("mcp.json"));
            let installed = text.is_ok_and(|text| config::json_has(&text, &self.connection));
            found.push((AgentClient::Cursor, installed));
        }
        found
            .into_iter()
            .map(|(client, installed)| AgentClientStatus {
                client,
                installed,
                removable: client.removable(),
            })
            .collect()
    }

    /// Gives `client` the server, replacing an entry of an older address or
    /// token. Claude Desktop asks the person itself.
    pub(crate) async fn install(&self, client: AgentClient) -> Result<(), CommandError> {
        match client {
            AgentClient::ClaudeCode => {
                // `mcp add` refuses a name that is taken.
                if self.claude_code_entry_exists() {
                    self.remove(client).await?;
                }
                let bearer = format!("Authorization: Bearer {}", self.connection.token);
                self.claude(&[
                    "mcp",
                    "add",
                    "--scope",
                    "user",
                    "--transport",
                    "http",
                    SERVER,
                    &self.connection.url,
                    "--header",
                    &bearer,
                ])
                .await
            }
            AgentClient::Codex => edit(&self.codex_folder().join("config.toml"), |text| {
                config::codex_with(text, Some(&self.connection))
            }),
            AgentClient::Cursor => edit(&self.cursor_folder().join("mcp.json"), |text| {
                config::json_with(text, Some(&self.connection))
            }),
            AgentClient::ClaudeDesktop => {
                let app = bundle::claude_desktop()
                    .ok_or_else(|| unfinished("Claude is not on this computer"))?;
                let path = bundle::write(&self.app, &self.connection.url, &self.token_path)?;
                self.app
                    .opener()
                    .open_path(path.to_string_lossy(), app.opens_with())
                    .map_err(failed(ErrorCode::AgentClientSetup))
            }
        }
    }

    /// Takes the server out of `client`. Claude Desktop removes its
    /// extensions only in its own settings.
    pub(crate) async fn remove(&self, client: AgentClient) -> Result<(), CommandError> {
        match client {
            AgentClient::ClaudeCode => {
                self.claude(&["mcp", "remove", "--scope", "user", SERVER])
                    .await
            }
            AgentClient::Codex => edit(&self.codex_folder().join("config.toml"), |text| {
                config::codex_with(text, None)
            }),
            AgentClient::Cursor => edit(&self.cursor_folder().join("mcp.json"), |text| {
                config::json_with(text, None)
            }),
            AgentClient::ClaudeDesktop => {
                Err(unfinished("Claude removes extensions in its settings"))
            }
        }
    }

    fn codex_folder(&self) -> PathBuf {
        self.home.join(".codex")
    }

    fn cursor_folder(&self) -> PathBuf {
        self.home.join(".cursor")
    }

    fn claude_code_config(&self) -> String {
        read(&self.home.join(".claude.json")).unwrap_or_default()
    }

    fn claude_code_has_it(&self) -> bool {
        config::json_has(&self.claude_code_config(), &self.connection)
    }

    fn claude_code_entry_exists(&self) -> bool {
        config::json_names_it(&self.claude_code_config())
    }

    /// Claude Code rewrites its file all the time it runs, so only its own
    /// command changes it.
    async fn claude(&self, args: &[&str]) -> Result<(), CommandError> {
        run_claude(args).await.map(|_| ()).map_err(|error| {
            // Its message may quote the command, and the command the token.
            unfinished(error.replace(&self.connection.token, "…"))
        })
    }
}

fn unfinished(detail: impl std::fmt::Display) -> CommandError {
    CommandError::new(ErrorCode::AgentClientSetup, detail)
}

/// The file's text; empty when there is none yet.
fn read(path: &Path) -> std::io::Result<String> {
    match std::fs::read_to_string(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(String::new()),
        text => text,
    }
}

/// Rewrites the file with `change`, in place of a file it links to.
fn edit(
    path: &Path,
    change: impl FnOnce(&str) -> Result<String, String>,
) -> Result<(), CommandError> {
    let before = read(path).map_err(unfinished)?;
    let after = change(&before).map_err(unfinished)?;
    if after == before {
        return Ok(());
    }
    let target = path.canonicalize().unwrap_or_else(|_| path.to_owned());
    durable_replace(&target, after.as_bytes()).map_err(|error| unfinished(failure_text(&error)))
}

async fn run_claude(args: &[&str]) -> Result<Output, String> {
    let mut command = claude().await?;
    command.args(args);
    run(&mut command).await
}

/// `claude` as the person's terminal finds it: a macOS app starts without the
/// PATH their shell sets. The shell is asked once per run: Settings lists the
/// assistants every time the window regains focus.
#[cfg(target_os = "macos")]
async fn claude() -> Result<Command, String> {
    static PATH: tokio::sync::OnceCell<String> = tokio::sync::OnceCell::const_new();
    let path = PATH
        .get_or_try_init(|| async {
            const MARK: &str = "isct-path:";
            let shell = std::env::var("SHELL").map_err(|_| "SHELL is not set")?;
            let shown =
                run(Command::new(shell)
                    .args(["-lic", &format!("printf '\\n{MARK}%s\\n' \"$PATH\"")]))
                .await?
                .stdout;
            String::from_utf8_lossy(&shown)
                .lines()
                .rev()
                .find_map(|line| line.strip_prefix(MARK).map(str::to_owned))
                .ok_or_else(|| "the shell did not say its PATH".to_owned())
        })
        .await?;
    let mut command = Command::new("claude");
    command.env("PATH", path);
    Ok(command)
}

/// `claude` as the system finds it: an `.exe`, or npm's `.cmd`, which a
/// program has to name in full to start.
#[cfg(target_os = "windows")]
async fn claude() -> Result<Command, String> {
    let system = PathBuf::from(std::env::var_os("SystemRoot").ok_or("SystemRoot is not set")?);
    for name in ["claude.exe", "claude.cmd"] {
        let mut search = Command::new(system.join("System32/where.exe"));
        if let Ok(found) = run(search.arg(name)).await {
            if let Some(path) = String::from_utf8_lossy(&found.stdout).lines().next() {
                return Ok(Command::new(path.trim()));
            }
        }
    }
    Err("claude was not found".into())
}

async fn run(command: &mut Command) -> Result<Output, String> {
    #[cfg(target_os = "windows")]
    command.creation_flags(windows::Win32::System::Threading::CREATE_NO_WINDOW.0);
    command
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    let output = tokio::time::timeout(PATIENCE, command.output())
        .await
        .map_err(|_| "it did not answer in time".to_owned())?
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        return Ok(output);
    }
    Err(format!(
        "{}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr).trim()
    ))
}

#[cfg(test)]
#[path = "../tests/agent_clients.rs"]
mod tests;
