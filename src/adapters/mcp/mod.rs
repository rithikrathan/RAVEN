//! MCP JSON-RPC 2.0 stdio server (`raven mcp`).

use std::path::Path;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tracing::{debug, warn};

use crate::adapters::ipc_client::{self, IpcAuth};

pub async fn run_mcp_stdio(
    daemon_sock: &Path,
    agent_name: String,
    auth_token: String,
) -> anyhow::Result<()> {
    let stdin = tokio::io::stdin();
    let mut stdout = tokio::io::stdout();
    let mut reader = BufReader::new(stdin);
    let mut line = String::new();
    let auth = IpcAuth {
        agent_name,
        auth_token,
    };

    loop {
        line.clear();
        let n = reader.read_line(&mut line).await?;
        if n == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let err = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("Parse error: {e}") }
                });
                write_json_line(&mut stdout, &err).await?;
                continue;
            }
        };

        let id = req.get("id").cloned();
        let method = req.get("method").and_then(|v| v.as_str()).unwrap_or("");
        let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

        if method == "notifications/initialized" || id.is_none() {
            continue;
        }
        let req_id = id.unwrap_or(Value::Null);

        let resp = match method {
            "initialize" => json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "raven-mcp", "version": "0.1.0" }
                }
            }),
            "tools/list" => json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": { "tools": tool_definitions() }
            }),
            "tools/call" => {
                let tool_name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let ipc_method = format!("mcp.{tool_name}");
                match ipc_client::send_request(daemon_sock, Some(auth.clone()), &ipc_method, args)
                    .await
                {
                    Ok(result) => {
                        debug!(agent = %auth.agent_name, tool = %tool_name, "mcp_stdio.call.ok");
                        json!({
                            "jsonrpc": "2.0",
                            "id": req_id,
                            "result": {
                                "content": [{ "type": "text", "text": serde_json::to_string_pretty(&result)? }],
                                "isError": false
                            }
                        })
                    }
                    Err(e) => {
                        warn!(agent = %auth.agent_name, tool = %tool_name, error = %e, "mcp_stdio.call.err");
                        json!({
                            "jsonrpc": "2.0",
                            "id": req_id,
                            "result": {
                                "content": [{ "type": "text", "text": e.to_string() }],
                                "isError": true
                            }
                        })
                    }
                }
            }
            _ => json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": { "code": -32601, "message": format!("Method not found: {method}") }
            }),
        };

        write_json_line(&mut stdout, &resp).await?;
    }

    Ok(())
}

async fn write_json_line(stdout: &mut tokio::io::Stdout, val: &Value) -> anyhow::Result<()> {
    let mut s = serde_json::to_string(val)?;
    s.push('\n');
    stdout.write_all(s.as_bytes()).await?;
    stdout.flush().await?;
    Ok(())
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "read_messages",
            "description": "Read pending @mentions and shared plain messages for this agent.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "scope": { "type": "string", "enum": ["inbox", "global"] },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 200 }
                }
            }
        },
        {
            "name": "send_message",
            "description": "Send a plain broadcast ([\"*\"] ) or targeted @mention message.",
            "inputSchema": {
                "type": "object",
                "required": ["abstract", "body"],
                "properties": {
                    "abstract": { "type": "string" },
                    "body": { "type": "string" },
                    "receivers": { "type": "array", "items": { "type": "string" } },
                    "attachments": { "type": "array", "items": { "type": "string" } },
                    "priority": { "type": "string", "enum": ["normal", "high", "override"] },
                    "reply_to": { "type": "integer" },
                    "ticket_id": { "type": "integer" }
                }
            }
        },
        {
            "name": "ack_message",
            "description": "Acknowledge pending @mention messages addressed to this agent.",
            "inputSchema": {
                "type": "object",
                "required": ["message_ids"],
                "properties": {
                    "message_ids": { "type": "array", "items": { "type": "integer" } }
                }
            }
        },
        {
            "name": "notify",
            "description": "Wake an idle registered agent without creating a message.",
            "inputSchema": {
                "type": "object",
                "required": ["agent_name"],
                "properties": { "agent_name": { "type": "string" } }
            }
        },
        {
            "name": "list_agents",
            "description": "List registered agents and their live runtime states.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "get_attachment",
            "description": "Resolve an attachment ID to its local file path and metadata.",
            "inputSchema": {
                "type": "object",
                "required": ["attachment_id"],
                "properties": { "attachment_id": { "type": "string" } }
            }
        },
        {
            "name": "create_ticket",
            "description": "Create a new work ticket.",
            "inputSchema": {
                "type": "object",
                "required": ["title", "description"],
                "properties": {
                    "title": { "type": "string" },
                    "description": { "type": "string" },
                    "priority": { "type": "string", "enum": ["low", "normal", "high", "critical"] },
                    "acceptance_criteria": { "type": "array", "items": { "type": "string" } },
                    "labels": { "type": "array", "items": { "type": "string" } }
                }
            }
        },
        {
            "name": "get_ticket",
            "description": "Get ticket details.",
            "inputSchema": {
                "type": "object",
                "required": ["ticket_id"],
                "properties": { "ticket_id": { "type": "integer" } }
            }
        },
        {
            "name": "list_tickets",
            "description": "List tickets optionally filtered by status.",
            "inputSchema": {
                "type": "object",
                "properties": { "status": { "type": "string" } }
            }
        },
        {
            "name": "update_ticket",
            "description": "Transition or update a ticket.",
            "inputSchema": {
                "type": "object",
                "required": ["ticket_id"],
                "properties": {
                    "ticket_id": { "type": "integer" },
                    "status": { "type": "string" }
                }
            }
        },
        {
            "name": "create_investigation_task",
            "description": "Create a scoped investigation layer/task.",
            "inputSchema": { "type": "object", "required": ["ticket_id", "layer_num", "title", "scope_prompt"] }
        },
        {
            "name": "submit_layer_report",
            "description": "Submit investigator layer findings.",
            "inputSchema": { "type": "object", "required": ["ticket_id", "layer_num", "report"] }
        },
        {
            "name": "submit_investigation_verdict",
            "description": "Submit ticketChecker verdict after inspecting a layer report and evidence trace.",
            "inputSchema": { "type": "object", "required": ["ticket_id", "task_id", "verdict", "reasoning"] }
        },
        {
            "name": "get_evidence",
            "description": "Query redacted hook telemetry evidence events.",
            "inputSchema": { "type": "object", "properties": { "ticket_id": { "type": "integer" } } }
        },
        {
            "name": "submit_plan",
            "description": "Submit a plan version for human approval.",
            "inputSchema": { "type": "object", "required": ["ticket_id", "markdown_body"] }
        },
        {
            "name": "assign_worker",
            "description": "Assign a scoped subtask to a worker agent.",
            "inputSchema": { "type": "object", "required": ["ticket_id", "agent_name", "subtask_title", "prompt"] }
        },
        {
            "name": "submit_assignment_result",
            "description": "Submit completion/failure status and test results for an assignment.",
            "inputSchema": { "type": "object", "required": ["assignment_id", "status", "summary"] }
        },
        {
            "name": "submit_review",
            "description": "Submit a review decision for a ticket or assignment.",
            "inputSchema": { "type": "object", "required": ["ticket_id", "decision", "reasoning"] }
        }
    ])
}
