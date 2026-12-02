//! NDJSON Unix domain socket client for CLI, `raven mcp`, and `raven hook`.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpcAuth {
    pub agent_name: String,
    pub auth_token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpcRequest {
    pub req_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth: Option<IpcAuth>,
    pub method: String,
    pub params: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpcErrorPayload {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpcResponse {
    pub req_id: String,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<IpcErrorPayload>,
}

#[derive(Debug, thiserror::Error)]
pub enum IpcClientError {
    #[error("failed to connect to daemon socket `{path}`: {source}")]
    Connect {
        path: String,
        #[source]
        source: std::io::Error,
    },

    #[error("ipc io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("ipc json error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("daemon returned `{code}`: {message}")]
    Remote { code: String, message: String },

    #[error("daemon closed connection without response")]
    UnexpectedEof,
}

pub async fn send_request(
    socket_path: &Path,
    auth: Option<IpcAuth>,
    method: &str,
    params: Value,
) -> Result<Value, IpcClientError> {
    let stream =
        UnixStream::connect(socket_path)
            .await
            .map_err(|source| IpcClientError::Connect {
                path: socket_path.display().to_string(),
                source,
            })?;
    let (reader, mut writer) = stream.into_split();

    let req = IpcRequest {
        req_id: Uuid::new_v4().to_string(),
        auth,
        method: method.to_string(),
        params,
    };

    let mut line = serde_json::to_string(&req)?;
    line.push('\n');
    writer.write_all(line.as_bytes()).await?;
    writer.flush().await?;

    let mut buf_reader = BufReader::new(reader);
    let mut resp_line = String::new();
    let n = buf_reader.read_line(&mut resp_line).await?;
    if n == 0 {
        return Err(IpcClientError::UnexpectedEof);
    }

    let resp: IpcResponse = serde_json::from_str(resp_line.trim_end())?;
    if resp.ok {
        Ok(resp.result.unwrap_or(Value::Null))
    } else if let Some(err) = resp.error {
        Err(IpcClientError::Remote {
            code: err.code,
            message: err.message,
        })
    } else {
        Err(IpcClientError::Remote {
            code: "INTERNAL".to_string(),
            message: "unknown daemon error".to_string(),
        })
    }
}

/// Sends a single fire-and-forget telemetry envelope to `telemetry.sock`.
pub async fn send_telemetry(socket_path: &Path, payload: Value) -> Result<(), IpcClientError> {
    let stream =
        UnixStream::connect(socket_path)
            .await
            .map_err(|source| IpcClientError::Connect {
                path: socket_path.display().to_string(),
                source,
            })?;
    let (reader, mut writer) = stream.into_split();
    let mut line = serde_json::to_string(&payload)?;
    line.push('\n');
    writer.write_all(line.as_bytes()).await?;
    writer.flush().await?;

    let mut buf_reader = BufReader::new(reader);
    let mut ack = String::new();
    let _ = buf_reader.read_line(&mut ack).await;
    Ok(())
}
