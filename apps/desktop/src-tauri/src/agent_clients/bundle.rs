//! The Claude Desktop extension (`.mcpb`): Claude asks the person, installs
//! it and runs it with the Node.js it ships. It holds where the token is
//! kept, never the token.
use super::{unfinished, SERVER};
use crate::CommandError;
use serde_json::{json, Value};
use std::{
    io::{Cursor, Write},
    path::{Path, PathBuf},
};
use tauri::Manager;
use zip::write::SimpleFileOptions;

const PROXY: &str = include_str!("claude-desktop.mjs");

pub(super) struct ClaudeDesktop {
    #[cfg(target_os = "macos")]
    path: String,
}

impl ClaudeDesktop {
    /// The app to open an extension with; Windows opens it by its type.
    pub(super) fn opens_with(&self) -> Option<String> {
        #[cfg(target_os = "macos")]
        return Some(self.path.clone());
        #[cfg(target_os = "windows")]
        None
    }
}

#[cfg(target_os = "macos")]
pub(super) fn claude_desktop() -> Option<ClaudeDesktop> {
    let id = objc2_foundation::NSString::from_str("com.anthropic.claudefordesktop");
    let url =
        objc2_app_kit::NSWorkspace::sharedWorkspace().URLForApplicationWithBundleIdentifier(&id)?;
    Some(ClaudeDesktop {
        path: url.path()?.to_string(),
    })
}

/// Whether anything on this computer opens extensions.
#[cfg(target_os = "windows")]
pub(super) fn claude_desktop() -> Option<ClaudeDesktop> {
    use std::os::windows::process::CommandExt;
    let system = PathBuf::from(std::env::var_os("SystemRoot")?);
    let known = std::process::Command::new(system.join("System32/reg.exe"))
        .args(["query", r"HKCR\.mcpb"])
        .creation_flags(windows::Win32::System::Threading::CREATE_NO_WINDOW.0)
        .output()
        .ok()?
        .status
        .success();
    known.then_some(ClaudeDesktop {})
}

/// Whether Claude has the extension: its folder of each one it installed
/// holds that one's manifest. Where that cannot be read, the person can
/// install it again, which replaces it.
pub(super) fn installed(app: &tauri::AppHandle) -> bool {
    app.path()
        .config_dir()
        .is_ok_and(|folder| is_among(&folder.join("Claude/Claude Extensions")))
}

pub(super) fn is_among(extensions: &Path) -> bool {
    std::fs::read_dir(extensions)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|extension| {
            std::fs::read_to_string(extension.path().join("manifest.json")).ok()
        })
        .filter_map(|manifest| serde_json::from_str::<Value>(&manifest).ok())
        .any(|manifest| manifest["name"] == SERVER)
}

/// Writes the extension where the app keeps files it can make again.
pub(super) fn write(
    app: &tauri::AppHandle,
    url: &str,
    token_path: &Path,
) -> Result<PathBuf, CommandError> {
    let folder = app.path().app_cache_dir().map_err(unfinished)?;
    std::fs::create_dir_all(&folder).map_err(unfinished)?;
    let path = folder.join(format!("{SERVER}.mcpb"));
    let name = app
        .config()
        .product_name
        .as_deref()
        .ok_or_else(|| unfinished("the app has no product name"))?;
    let contents = pack(name, url, token_path).map_err(unfinished)?;
    std::fs::write(&path, contents).map_err(unfinished)?;
    Ok(path)
}

pub(super) fn pack(
    display_name: &str,
    url: &str,
    token_path: &Path,
) -> zip::result::ZipResult<Vec<u8>> {
    let manifest = json!({
        "manifest_version": "0.3",
        "name": SERVER,
        "display_name": display_name,
        "version": env!("CARGO_PKG_VERSION"),
        "description": "Your Science Tokyo timetable, assignments and courses, from the IsctCompanion app on this computer.",
        "author": {"name": "IsctCompanion"},
        "server": {
            "type": "node",
            "entry_point": "server/index.mjs",
            "mcp_config": {
                "command": "node",
                "args": ["${__dirname}/server/index.mjs"],
                "env": {
                    "ISCT_MCP_URL": url,
                    "ISCT_MCP_TOKEN_FILE": token_path.to_string_lossy(),
                },
            },
        },
        "tools_generated": true,
        "compatibility": {"platforms": ["darwin", "win32"], "runtimes": {"node": ">=18.0.0"}},
    });
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, contents) in [
        ("manifest.json", manifest.to_string()),
        ("server/index.mjs", PROXY.to_owned()),
    ] {
        archive.start_file(name, options)?;
        archive.write_all(contents.as_bytes())?;
    }
    Ok(archive.finish()?.into_inner())
}
