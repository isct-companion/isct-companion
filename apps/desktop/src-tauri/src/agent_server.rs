//! Authenticated MCP Streamable HTTP endpoint owned by the desktop process.

use app_core::{
    agent::{AgentError, ToolSpec},
    error_code::{Coded, ErrorCode},
    runtime_tasks::RuntimeTasks,
    Core,
};
use axum::{
    body::Body,
    extract::{Request, State},
    http::{header, HeaderMap, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    Router,
};
use rmcp::{
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, Implementation, ListToolsResult,
        MetaObject, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
        ToolAnnotations,
    },
    service::RequestContext,
    transport::streamable_http_server::{
        session::local::LocalSessionManager, StreamableHttpServerConfig, StreamableHttpService,
    },
    ErrorData, RoleServer, ServerHandler,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    fs::OpenOptions,
    io::{ErrorKind, Read, Write},
    net::{Ipv4Addr, SocketAddrV4, TcpListener},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use subtle::ConstantTimeEq;
use tauri::Manager;
use tokio::sync::{Mutex, Semaphore};
use tokio_util::sync::CancellationToken;

const PORT: u16 = if cfg!(isolated_dev) { 47_833 } else { 47_832 };
const MAX_REQUEST: usize = 64 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(65);
const MAX_CONCURRENT_REQUESTS: usize = 8;

#[derive(Clone, Serialize)]
pub(crate) struct ConnectionInfo {
    pub(crate) url: String,
    pub(crate) token: String,
}

pub(crate) struct AgentServer {
    connection: ConnectionInfo,
    stop: CancellationToken,
    calls: RuntimeTasks,
    server: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
}

/// What Settings shows for agent access.
#[derive(Clone, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub(crate) enum AgentConnection {
    /// Allow local agents is off: no listener and no token.
    Off,
    Listening {
        url: String,
        token: String,
    },
    /// Enabled, but the listener could not start; Core tries again.
    Failed {
        error: String,
    },
}

enum AccessState {
    Off,
    Listening(AgentServer),
    Failed(String),
}

/// Owns the MCP listener for the lifetime of the "Allow local agents"
/// setting: the token is minted and the port bound only while it is on.
/// Core still rechecks permission on every tool call.
pub(crate) struct AgentAccess {
    core: Arc<Core>,
    token_path: PathBuf,
    port: u16,
    state: Mutex<AccessState>,
    closed: std::sync::atomic::AtomicBool,
}

/// Core's port into the listener: Core decides when it matches the setting
/// again (the setting changed, a failed start retried), the shell binds.
pub(crate) struct AgentListenerPort(pub(crate) tauri::AppHandle);

impl app_core::deadlines::AgentListener for AgentListenerPort {
    fn reconcile(&self, enabled: bool) -> app_core::net::BoxFuture<'_, Result<(), String>> {
        Box::pin(async move {
            let Some(access) = self.0.try_state::<AgentAccess>() else {
                return Ok(());
            };
            match access.apply(Ok(enabled)).await {
                AgentConnection::Failed { error } => Err(error),
                _ => Ok(()),
            }
        })
    }
}

impl AgentAccess {
    pub(crate) fn new(app: tauri::AppHandle) -> Result<Self, String> {
        let token_path = app
            .path()
            .app_data_dir()
            .map_err(|error| error.to_string())?
            .join("agent-token");
        let core = crate::core_ports::core(&app);
        Ok(Self::with(core, token_path, PORT))
    }

    fn with(core: Arc<Core>, token_path: PathBuf, port: u16) -> Self {
        Self {
            core,
            token_path,
            port,
            state: Mutex::new(AccessState::Off),
            closed: std::sync::atomic::AtomicBool::new(false),
        }
    }

    /// Start or stop the listener to match the stored setting. A read
    /// failure stops the listener (fail closed) and is reported.
    pub(crate) async fn reconcile(&self) -> AgentConnection {
        let core = self.core.clone();
        let enabled = tokio::task::spawn_blocking(move || core.store.agent_access_enabled())
            .await
            .map_err(|error| error.to_string())
            .and_then(|result| result.map_err(|error| error.to_string()));
        self.apply(enabled).await
    }

    /// Start or stop the listener to match `enabled`, the setting as read.
    async fn apply(&self, enabled: Result<bool, String>) -> AgentConnection {
        let mut state = self.state.lock().await;
        let closed = self.closed.load(std::sync::atomic::Ordering::Acquire);
        match (enabled, closed) {
            (Ok(true), false) => {
                if !matches!(*state, AccessState::Listening(_)) {
                    let next = match AgentServer::bind(
                        self.core.clone(),
                        self.token_path.clone(),
                        self.port,
                    )
                    .await
                    {
                        Ok(server) => AccessState::Listening(server),
                        Err(error) => {
                            if !matches!(&*state, AccessState::Failed(previous) if *previous == error)
                            {
                                log::error!("[mcp] server unavailable: {error}");
                            }
                            AccessState::Failed(error)
                        }
                    };
                    *state = next;
                }
            }
            (enabled, _) => {
                #[cfg(feature = "dev-web-diagnostics")]
                if let Ok(browser) = self.core.school_browser() {
                    browser.cancel_pending_open();
                }
                if let AccessState::Listening(server) =
                    std::mem::replace(&mut *state, AccessState::Off)
                {
                    server.shutdown().await;
                }
                // Calls admitted under the previous setting have now drained;
                // none may leave a route for the next authorization period.
                #[cfg(feature = "dev-web-diagnostics")]
                if let Ok(browser) = self.core.school_browser() {
                    browser.cancel_pending_open();
                }
                if let Err(error) = enabled {
                    log::error!("[mcp] agent access setting unavailable: {error}");
                    *state =
                        AccessState::Failed("The agent access setting could not be read.".into());
                }
            }
        }
        match &*state {
            AccessState::Off => AgentConnection::Off,
            AccessState::Listening(server) => AgentConnection::Listening {
                url: server.connection.url.clone(),
                token: server.connection.token.clone(),
            },
            AccessState::Failed(error) => AgentConnection::Failed {
                error: error.clone(),
            },
        }
    }

    /// Stop admission permanently and drain the listener, if any.
    pub(crate) async fn shutdown(&self) {
        self.closed
            .store(true, std::sync::atomic::Ordering::Release);
        let mut state = self.state.lock().await;
        if let AccessState::Listening(server) = std::mem::replace(&mut *state, AccessState::Off) {
            server.shutdown().await;
        }
    }
}

impl AgentServer {
    async fn bind(core: Arc<Core>, token_path: PathBuf, port: u16) -> Result<Self, String> {
        let token = load_or_create_token(&token_path)?;
        let listener =
            TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)).map_err(|error| {
                if error.kind() == ErrorKind::AddrInUse {
                    format!("The MCP port {port} is already in use.")
                } else {
                    format!("Could not bind the MCP server: {error}")
                }
            })?;
        listener
            .set_nonblocking(true)
            .map_err(|error| format!("Could not configure the MCP listener: {error}"))?;
        let address = listener.local_addr().map_err(|error| error.to_string())?;
        let listener = tokio::net::TcpListener::from_std(listener)
            .map_err(|error| format!("Could not initialize the MCP listener: {error}"))?;
        let connection = ConnectionInfo {
            url: format!("http://{address}/mcp"),
            token,
        };
        let stop = CancellationToken::new();
        let calls = RuntimeTasks::default();
        let router = router(
            core,
            &connection,
            address.port(),
            stop.clone(),
            calls.clone(),
        );
        let server_stop = stop.clone();
        let server = tauri::async_runtime::spawn(async move {
            if let Err(error) = axum::serve(listener, router)
                .with_graceful_shutdown(server_stop.cancelled_owned())
                .await
            {
                log::error!("MCP server stopped unexpectedly: {error}");
            }
        });
        Ok(Self {
            connection,
            stop,
            calls,
            server: Mutex::new(Some(server)),
        })
    }

    #[cfg(test)]
    pub(crate) fn connection(&self) -> ConnectionInfo {
        self.connection.clone()
    }

    pub(crate) async fn shutdown(&self) {
        self.calls.close();
        self.stop.cancel();
        if let Some(server) = self.server.lock().await.take() {
            let _ = server.await;
        }
        self.calls.wait().await;
    }
}

fn load_or_create_token(path: &Path) -> Result<String, String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    match read_token(path) {
        Ok(token) => return Ok(token),
        Err(error) if error.kind() != ErrorKind::NotFound => return Err(error.to_string()),
        Err(_) => {}
    }
    let token = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let temporary = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4().simple()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    match options.open(&temporary) {
        Ok(mut file) => {
            if let Err(error) = file
                .write_all(token.as_bytes())
                .and_then(|_| file.sync_all())
            {
                drop(file);
                let _ = std::fs::remove_file(&temporary);
                return Err(error.to_string());
            }
            drop(file);
            match std::fs::hard_link(&temporary, path) {
                Ok(()) => {
                    let _ = std::fs::remove_file(&temporary);
                    Ok(token)
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                    let _ = std::fs::remove_file(&temporary);
                    read_token(path).map_err(|error| error.to_string())
                }
                Err(error) => {
                    let _ = std::fs::remove_file(&temporary);
                    Err(error.to_string())
                }
            }
        }
        Err(error) => Err(error.to_string()),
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

#[derive(Clone)]
struct HttpPolicy {
    token: Arc<str>,
    permits: Arc<Semaphore>,
}

fn router(
    core: Arc<Core>,
    connection: &ConnectionInfo,
    port: u16,
    stop: CancellationToken,
    calls: RuntimeTasks,
) -> Router {
    let handler = AgentHandler {
        core,
        calls,
        work: Arc::new(Semaphore::new(MAX_CONCURRENT_REQUESTS)),
    };
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_cancellation_token(stop)
        .with_allowed_hosts([format!("127.0.0.1:{port}"), format!("localhost:{port}")])
        .with_allowed_origins([
            format!("http://127.0.0.1:{port}"),
            format!("http://localhost:{port}"),
        ])
        .with_max_request_body_bytes(MAX_REQUEST);
    let service: StreamableHttpService<AgentHandler, LocalSessionManager> =
        StreamableHttpService::new(move || Ok(handler.clone()), Default::default(), config);
    let policy = HttpPolicy {
        token: Arc::from(connection.token.as_str()),
        permits: Arc::new(Semaphore::new(MAX_CONCURRENT_REQUESTS)),
    };
    Router::new()
        .nest_service("/mcp", service)
        .layer(middleware::from_fn_with_state(policy, authorize_and_bound))
}

async fn authorize_and_bound(
    State(policy): State<HttpPolicy>,
    request: Request<Body>,
    next: Next,
) -> Response {
    if !authorized(request.headers(), &policy.token) {
        return (StatusCode::UNAUTHORIZED, "Unauthorized").into_response();
    }
    let Ok(_permit) = policy.permits.try_acquire_owned() else {
        return (StatusCode::TOO_MANY_REQUESTS, "Too many MCP requests").into_response();
    };
    match tokio::time::timeout(REQUEST_TIMEOUT, next.run(request)).await {
        Ok(response) => response,
        Err(_) => (StatusCode::REQUEST_TIMEOUT, "MCP request timed out").into_response(),
    }
}

fn authorized(headers: &HeaderMap, expected: &str) -> bool {
    let Some(value) = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
    else {
        return false;
    };
    value.len() == expected.len() && value.as_bytes().ct_eq(expected.as_bytes()).into()
}

#[derive(Clone)]
struct AgentHandler {
    core: Arc<Core>,
    calls: RuntimeTasks,
    work: Arc<Semaphore>,
}

impl AgentHandler {
    async fn execute(&self, name: String, arguments: Value) -> Result<Value, String> {
        let permit = self
            .work
            .clone()
            .try_acquire_owned()
            .map_err(|_| "Too many MCP tool calls are still running.".to_string())?;
        let (send, receive) = tokio::sync::oneshot::channel();
        let core = self.core.clone();
        if !self.calls.spawn(async move {
            let _permit = permit;
            let result = tokio::task::spawn_blocking(move || {
                core.agent.call(&name, arguments).map_err(client_error)
            })
            .await
            .map_err(|error| {
                log::error!("[mcp] tool worker failed: {error}");
                INTERNAL_ERROR.to_string()
            })
            .and_then(|result| result);
            // Core publishes committed writes and schedules cloud capture.
            let _ = send.send(result);
        }) {
            return Err("The MCP server is shutting down.".into());
        }
        receive
            .await
            .map_err(|_| "The MCP request stopped before completion.".to_string())?
    }
}

const INTERNAL_ERROR: &str = "IsctCompanion could not complete the request. Try again later.";

/// A failure as `{code, message}`: the stable code is what an agent acts
/// on. Domain messages are the client's to read; local storage,
/// compatibility and internal failures can carry paths or SQL text, so
/// clients get a generic message and the details go to the local log.
fn client_error(error: AgentError) -> String {
    let code = error.code();
    let message = if matches!(
        code,
        ErrorCode::Storage | ErrorCode::Compatibility | ErrorCode::Internal
    ) {
        log::error!("[mcp] tool failed: {error}");
        INTERNAL_ERROR.to_string()
    } else {
        error.to_string()
    };
    json!({"code": code.name(), "message": message}).to_string()
}

impl ServerHandler for AgentHandler {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(
            Implementation::new("IsctCompanion", env!("CARGO_PKG_VERSION")),
        )
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let core = self.core.clone();
        let permit = self.work.clone().try_acquire_owned().map_err(|_| {
            ErrorData::internal_error("Too many MCP operations are still running.", None)
        })?;
        let enabled = self
            .calls
            .run(async move {
                let _permit = permit;
                tokio::task::spawn_blocking(move || core.store.agent_access_enabled()).await
            })
            .await
            .map_err(|error| error.to_string())
            .and_then(|joined| joined.map_err(|error| error.to_string()))
            .and_then(|enabled| enabled.map_err(|error| error.to_string()))
            .map_err(|error| {
                log::error!("[mcp] tool list failed: {error}");
                ErrorData::internal_error(INTERNAL_ERROR, None)
            })?;
        Ok(ListToolsResult::with_all_items(if enabled {
            app_core::agent::tools().iter().map(tool).collect()
        } else {
            Vec::new()
        }))
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        app_core::agent::tools()
            .iter()
            .find(|tool| tool.name == name)
            .map(tool)
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        if self.get_tool(&request.name).is_none() {
            return Err(ErrorData::invalid_params(
                "Unknown IsctCompanion tool.",
                None,
            ));
        }
        let arguments = Value::Object(request.arguments.unwrap_or_default());
        let result = match self.execute(request.name.into_owned(), arguments).await {
            Ok(value) => tool_result(value),
            Err(error) => CallToolResult::error(vec![rmcp::model::ContentBlock::text(error)]),
        };
        Ok(result.into())
    }
}

/// Core answers every tool with an object, so it is also the structured
/// result its output schema describes.
fn tool_result(value: Value) -> CallToolResult {
    let mut result =
        CallToolResult::success(vec![rmcp::model::ContentBlock::text(value.to_string())]);
    result.structured_content = Some(value);
    result
}

/// A Core tool contract as MCP lists it. Core's registry decides every hint
/// and the `_meta`; this only spells them in rmcp's types.
fn tool(spec: &ToolSpec) -> Tool {
    let mut annotations = ToolAnnotations::new()
        .read_only(spec.read_only)
        .idempotent(spec.idempotent)
        .open_world(spec.open_world);
    if !spec.read_only {
        annotations = annotations.destructive(spec.destructive);
    }
    let tool = Tool::new(
        spec.name,
        spec.description,
        Arc::new(spec.input_schema.clone()),
    )
    .with_raw_output_schema(Arc::new(spec.output_schema.clone()))
    .with_annotations(annotations);
    if spec.meta.is_empty() {
        tool
    } else {
        tool.with_meta(MetaObject(spec.meta.clone()))
    }
}

#[cfg(test)]
#[path = "tests/agent_server.rs"]
mod tests;
