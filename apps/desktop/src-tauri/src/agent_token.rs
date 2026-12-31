//! The MCP server's bearer token, kept in a file only its owner reads.
use std::{
    fs::OpenOptions,
    io::{ErrorKind, Read, Write},
    path::Path,
};

pub(crate) fn load_or_create_token(path: &Path) -> std::io::Result<String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    match read_token(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => create_token(path),
        read => read,
    }
}

/// Writes a new token whole beside `path`, then links it there. A link never
/// replaces: of two that start at once, both use the first one's.
fn create_token(path: &Path) -> std::io::Result<String> {
    let token = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
    let temporary = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4().simple()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temporary)?;
    let written = file
        .write_all(token.as_bytes())
        .and_then(|_| file.sync_all());
    drop(file);

    let linked = written.and_then(|_| std::fs::hard_link(&temporary, path));
    let _ = std::fs::remove_file(&temporary);
    match linked {
        Err(error) if error.kind() == ErrorKind::AlreadyExists => read_token(path),
        linked => linked.map(|_| token),
    }
}

fn read_token(path: &Path) -> std::io::Result<String> {
    let metadata = std::fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(std::io::Error::new(
            ErrorKind::InvalidData,
            "The MCP authorization token must be a regular file.",
        ));
    }
    let mut token = String::new();
    OpenOptions::new()
        .read(true)
        .open(path)?
        .take(128)
        .read_to_string(&mut token)?;
    let token = token.trim().to_owned();
    if token.len() != 64 || !token.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(std::io::Error::new(
            ErrorKind::InvalidData,
            "The MCP authorization token is invalid.",
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(token)
}
