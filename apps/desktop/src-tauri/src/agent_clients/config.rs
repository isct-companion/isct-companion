//! The server's entry in the files Codex, Cursor and Claude Code keep.
use super::SERVER;
use crate::agent_server::ConnectionInfo;
use indexmap::IndexMap;
use serde_json::{json, value::RawValue, Value};
use toml_edit::{DocumentMut, InlineTable, Item, Table};

fn bearer(connection: &ConnectionInfo) -> String {
    format!("Bearer {}", connection.token)
}

/// Whether Codex's `config.toml` has the server at this address and token.
pub(super) fn codex_has(text: &str, connection: &ConnectionInfo) -> bool {
    let Ok(document) = text.parse::<DocumentMut>() else {
        return false;
    };
    let entry = document.get("mcp_servers").and_then(|all| all.get(SERVER));
    let field = |item: Option<&Item>| item.and_then(Item::as_str).map(str::to_owned);
    field(entry.and_then(|entry| entry.get("url"))).as_ref() == Some(&connection.url)
        && field(
            entry
                .and_then(|entry| entry.get("http_headers"))
                .and_then(|headers| headers.get("Authorization")),
        ) == Some(bearer(connection))
}

/// `text` with the server's entry, or without one. What the person set on the
/// entry besides (approvals, timeouts) stays, and so do comments.
pub(super) fn codex_with(
    text: &str,
    connection: Option<&ConnectionInfo>,
) -> Result<String, String> {
    let mut document = text
        .parse::<DocumentMut>()
        .map_err(|error| error.to_string())?;
    let servers = document.entry("mcp_servers").or_insert_with(|| {
        let mut table = Table::new();
        // Its own header line only once it has something besides servers.
        table.set_implicit(true);
        Item::Table(table)
    });
    let servers = servers
        .as_table_like_mut()
        .ok_or("mcp_servers is not a table")?;
    match connection {
        None => {
            if servers.remove(SERVER).is_none() {
                return Ok(text.to_owned());
            }
        }
        Some(connection) => {
            let entry = servers
                .entry(SERVER)
                .or_insert_with(|| Item::Table(Table::new()))
                .as_table_like_mut()
                .ok_or("the server's entry is not a table")?;
            // What starts a program belongs to another kind of entry.
            for other in ["command", "args", "env", "bearer_token_env_var"] {
                entry.remove(other);
            }
            entry.insert("url", toml_edit::value(&connection.url));
            let mut headers = InlineTable::new();
            headers.insert("Authorization", bearer(connection).into());
            entry.insert("http_headers", toml_edit::value(headers));
        }
    }
    Ok(document.to_string())
}

/// A JSON object with every value as it was written, in its order.
type Object = IndexMap<String, Box<RawValue>>;

const SERVERS: &str = "mcpServers";

fn object(text: &str) -> Result<Object, String> {
    if text.trim().is_empty() {
        return Ok(Object::new());
    }
    serde_json::from_str(text).map_err(|error| error.to_string())
}

fn entry(text: &str) -> Option<Value> {
    let servers = object(object(text).ok()?.get(SERVERS)?.get()).ok()?;
    serde_json::from_str(servers.get(SERVER)?.get()).ok()
}

/// Whether the file names the server at all, at any address.
pub(super) fn json_names_it(text: &str) -> bool {
    entry(text).is_some()
}

/// Whether the file's `mcpServers` has the server at this address and token.
pub(super) fn json_has(text: &str, connection: &ConnectionInfo) -> bool {
    entry(text).is_some_and(|entry| {
        entry["url"] == connection.url.as_str()
            && entry["headers"]["Authorization"] == bearer(connection).as_str()
    })
}

/// `text` with the server in its `mcpServers`, or without it.
pub(super) fn json_with(text: &str, connection: Option<&ConnectionInfo>) -> Result<String, String> {
    let mut root = object(text)?;
    let mut servers = match root.get(SERVERS) {
        Some(servers) => object(servers.get())?,
        None => Object::new(),
    };
    match connection {
        None => {
            if servers.shift_remove(SERVER).is_none() {
                return Ok(text.to_owned());
            }
        }
        Some(connection) => {
            let entry = json!({
                "url": connection.url,
                "headers": {"Authorization": bearer(connection)},
            });
            servers.insert(SERVER.into(), raw(&entry)?);
        }
    }
    root.insert(SERVERS.into(), raw(&servers)?);
    serde_json::to_string_pretty(&root)
        .map(|text| text + "\n")
        .map_err(|error| error.to_string())
}

fn raw(value: &impl serde::Serialize) -> Result<Box<RawValue>, String> {
    serde_json::value::to_raw_value(value).map_err(|error| error.to_string())
}
