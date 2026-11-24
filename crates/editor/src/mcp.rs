//! The editor's MCP server (docs/editor.md): agents edit the package through the same
//! commands as the editor's own controls, so their changes share the undo history, show
//! at once and save with Cmd+S. `rmcp`'s Streamable HTTP service runs on a thread of its
//! own on loopback (`127.0.0.1`); `rmcp` checks the Host header (loopback only) and every
//! present Origin is refused, and requests must carry the per-install token. The tools
//! are the editor's one table (`crate::tools`); calls travel to the editor's thread as
//! [`Call`]s and come back with their answer, the same way for the assistant.

use crate::tools::{self, Reply, Spec};
use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ListToolsResult,
        PaginatedRequestParams, ServerCapabilities, ServerConfig,
    },
    service::RequestContext,
    transport::{
        StreamableHttpServerConfig, StreamableHttpService,
        streamable_http_server::session::local::LocalSessionManager,
    },
};
use serde_json::Value;
use std::sync::{Arc, mpsc};

/// The port the server listens on by default.
pub const PORT: u16 = 7431;

/// The port to serve on: `CANOPY_MCP_PORT` when set (several checkouts on one machine
/// each run their own server), otherwise [`PORT`].
pub fn port() -> u16 {
    std::env::var("CANOPY_MCP_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(PORT)
}

/// A tool call on its way to the editor, with where its answer goes.
pub struct Call {
    pub tool: &'static Spec,
    pub args: Value,
    pub reply: Reply,
}

/// Sends the call of tool `name` with `args` to the editor and waits for its answer as
/// long as the tool's timing allows: MCP's calls and the assistant's go this one way.
pub async fn ask(calls: &mpsc::Sender<Call>, name: &str, args: Value) -> Result<Value, String> {
    let tool = tools::spec(name).ok_or_else(|| format!("No tool {name}."))?;
    let (reply, answer) = tokio::sync::oneshot::channel();
    calls
        .send(Call { tool, args, reply })
        .map_err(|_| "The editor is closed.".to_string())?;
    match tokio::time::timeout(tool.timing.timeout(), answer).await {
        Ok(Ok(answer)) => answer,
        Ok(Err(_)) => Err("The editor dropped the call.".into()),
        Err(_) => Err("The editor did not answer in time.".into()),
    }
}

/// The picture an answer carries: its field (`png` or `jpeg`, base64) and media type.
/// What else the answer holds goes beside it as text.
pub fn picture_of(answer: &serde_json::Map<String, Value>) -> Option<(&'static str, &'static str)> {
    [("png", "image/png"), ("jpeg", "image/jpeg")]
        .into_iter()
        .find(|(key, _)| answer.get(*key).is_some_and(Value::is_string))
}

/// An answer as MCP's tool result: a picture as an image with the rest beside it as
/// text, anything else as JSON text, a failure as an error.
fn result(answer: Result<Value, String>) -> CallToolResult {
    let text =
        |value: &Value| ContentBlock::text(serde_json::to_string_pretty(value).unwrap_or_default());
    match answer {
        Ok(Value::Object(mut answer)) if picture_of(&answer).is_some() => {
            let (key, media) = picture_of(&answer).expect("checked");
            let data = answer
                .remove(key)
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default();
            let mut blocks = vec![ContentBlock::image(data, media)];
            if !answer.is_empty() {
                blocks.push(text(&Value::Object(answer)));
            }
            CallToolResult::success(blocks)
        }
        Ok(value) => CallToolResult::success(vec![text(&value)]),
        Err(message) => CallToolResult::error(vec![ContentBlock::text(message)]),
    }
}

/// What the server tells agents first: how the editor works, then the tools by group.
fn instructions() -> String {
    format!(
        "Edits the game's base package (units, buildings, items, abilities, effects, races, \
         rules, assets, maps, campaigns) through the open editor, as one undo history with \
         the user's own edits. Find documents with list_elements, read them with \
         read_document and their shape with document_schema, change them with edit (one \
         undo step per call), check with problems, and save only when asked. The skill \
         canopy-editor (read_skill) explains every tool; the canopy-* skills the formats.\n{}",
        tools::overview()
    )
}

#[derive(Clone)]
struct Handler {
    calls: mpsc::Sender<Call>,
}

impl ServerHandler for Handler {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(rmcp::model::Implementation::new(
                "Under the Canopy editor",
                env!("CARGO_PKG_VERSION"),
            ))
            .with_instructions(instructions())
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(tools::definitions()))
    }

    fn get_tool(&self, name: &str) -> Option<rmcp::model::Tool> {
        tools::definitions().into_iter().find(|t| t.name == name)
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let args = request.arguments.map_or(Value::Null, Value::Object);
        Ok(result(ask(&self.calls, &request.name, args).await).into())
    }
}

/// A running server; dropping it stops it.
pub struct Server {
    pub port: u16,
    cancel: tokio_util::sync::CancellationToken,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.cancel.cancel();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The command that adds the server to Claude Code.
pub fn claude_command(port: u16, token: &str) -> String {
    format!(
        "claude mcp add --transport http canopy http://127.0.0.1:{port}/mcp --header \"Authorization: Bearer {token}\""
    )
}

/// Starts the server on `port`; tool calls go to `calls`.
pub fn start(port: u16, token: String, calls: mpsc::Sender<Call>) -> std::io::Result<Server> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", port))?;
    listener.set_nonblocking(true)?;
    let config = StreamableHttpServerConfig::default().enforce_origin_validation();
    let cancel = config.cancellation_token.clone();
    let stop = cancel.clone();
    let thread = std::thread::Builder::new()
        .name("editor mcp".into())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => {
                    tracing::warn!(%error, "editor: MCP runtime");
                    return;
                }
            };
            runtime.block_on(serve(listener, token, calls, config, stop));
        })?;
    tracing::info!(port, "editor: MCP server started");
    Ok(Server {
        port,
        cancel,
        thread: Some(thread),
    })
}

async fn serve(
    listener: std::net::TcpListener,
    token: String,
    calls: mpsc::Sender<Call>,
    config: StreamableHttpServerConfig,
    stop: tokio_util::sync::CancellationToken,
) {
    let Ok(listener) = tokio::net::TcpListener::from_std(listener) else {
        return;
    };
    let service = StreamableHttpService::new(
        move || {
            Ok(Handler {
                calls: calls.clone(),
            })
        },
        Arc::new(LocalSessionManager::default()),
        config,
    );
    let expected = Arc::new(format!("Bearer {token}"));
    loop {
        let stream = tokio::select! {
            _ = stop.cancelled() => return,
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) => stream,
                Err(_) => continue,
            },
        };
        let service = service.clone();
        let expected = expected.clone();
        let stop = stop.clone();
        tokio::spawn(async move {
            let handle =
                hyper::service::service_fn(move |request: http::Request<hyper::body::Incoming>| {
                    let mut service = service.clone();
                    let expected = expected.clone();
                    async move {
                        let authorized = request
                            .headers()
                            .get(http::header::AUTHORIZATION)
                            .and_then(|v| v.to_str().ok())
                            == Some(expected.as_str());
                        if request.uri().path() != "/mcp" {
                            return Ok::<_, std::convert::Infallible>(plain(
                                http::StatusCode::NOT_FOUND,
                                "not found",
                            ));
                        }
                        if !authorized {
                            return Ok(plain(
                                http::StatusCode::UNAUTHORIZED,
                                "the editor's token is required",
                            ));
                        }
                        let response = tower_service::Service::call(&mut service, request).await;
                        Ok(response.unwrap_or_else(|never| match never {}))
                    }
                });
            let connection = hyper::server::conn::http1::Builder::new()
                .serve_connection(hyper_util::rt::TokioIo::new(stream), handle);
            tokio::select! {
                _ = connection => {}
                _ = stop.cancelled() => {}
            }
        });
    }
}

type Body = http_body_util::combinators::BoxBody<Bytes, std::convert::Infallible>;

fn plain(status: http::StatusCode, text: &'static str) -> http::Response<Body> {
    let mut response = http::Response::new(Full::new(Bytes::from(text)).boxed());
    *response.status_mut() = status;
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::Duration;

    /// The answer to `name`'s call when the editor takes `seconds` to give it.
    fn answer_after(name: &str, seconds: u64) -> Result<Value, String> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .unwrap();
        runtime.block_on(async {
            let (calls, editor) = mpsc::channel();
            let name = name.to_string();
            let asked = tokio::spawn(async move { ask(&calls, &name, json!({})).await });
            tokio::task::yield_now().await;
            let call = editor.try_recv().expect("the call reached the editor");
            tokio::time::advance(Duration::from_secs(seconds)).await;
            tokio::task::yield_now().await;
            let _ = call.reply.send(Ok(json!("done")));
            asked.await.unwrap()
        })
    }

    #[test]
    fn a_tool_that_answers_later_is_waited_for_on_every_path() {
        // A lab run plays a whole scenario on a thread: two minutes is still in time.
        assert_eq!(answer_after("lab_run", 120), Ok(json!("done")));
        assert!(answer_after("status", 120).is_err());
    }
}
