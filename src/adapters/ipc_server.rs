//! NDJSON Unix domain socket servers for `daemon.sock` and `telemetry.sock`.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::mpsc;
use tracing::{debug, info, warn};

use crate::adapters::ipc_client::{IpcErrorPayload, IpcRequest, IpcResponse};
use crate::services::AppContext;
use crate::storage::repos::agents_repo;

const MAX_LINE_BYTES: usize = 4 * 1024 * 1024;

pub async fn serve_daemon_socket(socket_path: &Path, ctx: Arc<AppContext>) -> std::io::Result<()> {
    if socket_path.exists() {
        let _ = std::fs::remove_file(socket_path);
    }
    if let Some(parent) = socket_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let listener = UnixListener::bind(socket_path)?;
    std::fs::set_permissions(socket_path, std::fs::Permissions::from_mode(0o600))?;

    loop {
        let (stream, _) = listener.accept().await?;
        let ctx_clone = Arc::clone(&ctx);
        tokio::spawn(async move {
            let _ = handle_daemon_connection(stream, ctx_clone).await;
        });
    }
}

pub async fn serve_telemetry_socket(
    socket_path: &Path,
    tx: mpsc::Sender<Value>,
) -> std::io::Result<()> {
    if socket_path.exists() {
        let _ = std::fs::remove_file(socket_path);
    }
    if let Some(parent) = socket_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let listener = UnixListener::bind(socket_path)?;
    std::fs::set_permissions(socket_path, std::fs::Permissions::from_mode(0o600))?;

    loop {
        let (stream, _) = listener.accept().await?;
        let tx_clone = tx.clone();
        tokio::spawn(async move {
            let _ = handle_telemetry_connection(stream, tx_clone).await;
        });
    }
}

async fn handle_telemetry_connection(
    stream: UnixStream,
    tx: mpsc::Sender<Value>,
) -> std::io::Result<()> {
    let (reader, mut writer) = stream.into_split();
    let mut buf = BufReader::new(reader);
    let mut line = String::new();
    let n = buf.read_line(&mut line).await?;
    if n > 0 && n <= MAX_LINE_BYTES {
        match serde_json::from_str::<Value>(line.trim_end()) {
            Ok(val) => {
                if let Err(e) = tx.try_send(val) {
                    warn!(error = %e, "telemetry_socket.channel_dropped");
                }
            }
            Err(e) => {
                warn!(error = %e, bytes = n, "telemetry_socket.invalid_json");
            }
        }
    } else if n > MAX_LINE_BYTES {
        warn!(bytes = n, max = MAX_LINE_BYTES, "telemetry_socket.oversized_line");
    }
    writer.write_all(b"{\"ok\":true}\n").await?;
    writer.flush().await?;
    Ok(())
}

async fn handle_daemon_connection(stream: UnixStream, ctx: Arc<AppContext>) -> std::io::Result<()> {
    let (reader, mut writer) = stream.into_split();
    let mut buf = BufReader::new(reader);
    let mut line = String::new();

    loop {
        line.clear();
        let n = buf.read_line(&mut line).await?;
        if n == 0 {
            break;
        }
        if n > MAX_LINE_BYTES {
            let resp = IpcResponse {
                req_id: String::new(),
                ok: false,
                result: None,
                error: Some(IpcErrorPayload {
                    code: "INVALID_INPUT".to_string(),
                    message: "frame exceeds 4 MiB limit".to_string(),
                    details: None,
                }),
            };
            let mut out = serde_json::to_string(&resp).unwrap_or_default();
            out.push('\n');
            writer.write_all(out.as_bytes()).await?;
            break;
        }

        let req: IpcRequest = match serde_json::from_str(line.trim_end()) {
            Ok(r) => r,
            Err(e) => {
                let resp = IpcResponse {
                    req_id: String::new(),
                    ok: false,
                    result: None,
                    error: Some(IpcErrorPayload {
                        code: "INVALID_INPUT".to_string(),
                        message: format!("malformed request json: {e}"),
                        details: None,
                    }),
                };
                let mut out = serde_json::to_string(&resp).unwrap_or_default();
                out.push('\n');
                writer.write_all(out.as_bytes()).await?;
                continue;
            }
        };

        let resp = dispatch_ipc_request(&ctx, req).await;
        let mut out = serde_json::to_string(&resp).unwrap_or_default();
        out.push('\n');
        writer.write_all(out.as_bytes()).await?;
        writer.flush().await?;
    }

    Ok(())
}

async fn dispatch_ipc_request(ctx: &AppContext, req: IpcRequest) -> IpcResponse {
    let req_id = req.req_id.clone();

    if req.method.starts_with("mcp.") {
        let Some(auth) = req.auth.as_ref() else {
            return err_resp(req_id, "UNAUTHORIZED", "missing agent auth");
        };
        let agent = match ctx
            .db
            .run({
                let name = auth.agent_name.clone();
                move |conn| agents_repo::get_agent_by_name(conn, &name)
            })
            .await
        {
            Ok(Some(a)) if a.auth_token == auth.auth_token => a,
            Ok(_) => return err_resp(req_id, "UNAUTHORIZED", "invalid agent credentials"),
            Err(e) => return err_resp(req_id, "INTERNAL", &e.to_string()),
        };

        return match ctx.handle_mcp_call(&agent, &req.method, req.params).await {
            Ok(result) => {
                info!(agent = %agent.name, method = %req.method, "ipc.mcp.ok");
                IpcResponse {
                    req_id,
                    ok: true,
                    result: Some(result),
                    error: None,
                }
            }
            Err(e) => {
                warn!(agent = %agent.name, method = %req.method, code = e.code(), error = %e, "ipc.mcp.err");
                err_resp(req_id, e.code(), &e.to_string())
            }
        };
    }

    let method = req.method.clone();
    let resp = match req.method.as_str() {
        "daemon.ping" => IpcResponse {
            req_id,
            ok: true,
            result: Some(json!({ "pong": true, "pid": std::process::id() })),
            error: None,
        },
        "daemon.shutdown" => {
            ctx.shutdown_notify.notify_waiters();
            IpcResponse {
                req_id,
                ok: true,
                result: Some(json!({ "shutting_down": true })),
                error: None,
            }
        }
        "daemon.status" => match ctx.daemon_status().await {
            Ok(val) => IpcResponse {
                req_id,
                ok: true,
                result: Some(val),
                error: None,
            },
            Err(e) => err_resp(req_id, e.code(), &e.to_string()),
        },
        "agent.register" => match ctx.register_agent(req.params).await {
            Ok(val) => IpcResponse {
                req_id,
                ok: true,
                result: Some(val),
                error: None,
            },
            Err(e) => err_resp(req_id, e.code(), &e.to_string()),
        },
        "agent.unregister" => match ctx.unregister_agent(req.params).await {
            Ok(val) => IpcResponse {
                req_id,
                ok: true,
                result: Some(val),
                error: None,
            },
            Err(e) => err_resp(req_id, e.code(), &e.to_string()),
        },
        "agent.list" => match ctx.list_agents_summary().await {
            Ok(val) => IpcResponse {
                req_id,
                ok: true,
                result: Some(val),
                error: None,
            },
            Err(e) => err_resp(req_id, e.code(), &e.to_string()),
        },
        _ => err_resp(
            req_id,
            "INVALID_INPUT",
            &format!("unknown method `{}`", req.method),
        ),
    };
    if resp.ok {
        if matches!(method.as_str(), "daemon.ping" | "daemon.status" | "agent.list") {
            debug!(method = %method, "ipc.ok");
        } else {
            info!(method = %method, "ipc.ok");
        }
    } else if let Some(ref err) = resp.error {
        warn!(method = %method, code = %err.code, message = %err.message, "ipc.err");
    }
    resp
}

fn err_resp(req_id: String, code: &str, message: &str) -> IpcResponse {
    warn!(req_id = %req_id, code, message, "ipc.err_resp");
    IpcResponse {
        req_id,
        ok: false,
        result: None,
        error: Some(IpcErrorPayload {
            code: code.to_string(),
            message: message.to_string(),
            details: None,
        }),
    }
}
