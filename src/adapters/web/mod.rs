//! Axum HTTP REST API, WebSocket event stream, and static SPA server.

use std::collections::HashSet;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{Multipart, Path as AxumPath, Query, State};
use axum::http::{Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, patch, post, put};
use serde::Deserialize;
use serde_json::{Value, json};
use tower_http::cors::CorsLayer;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;
use tracing::{debug, info, warn};

use crate::domain::ticketing::{AcceptanceCriterion, TicketStatus, validate_ticket_transition};
use crate::services::AppContext;
use crate::storage::media;
use crate::storage::repos::{
    agents_repo, approvals_repo, events_repo, messages_repo, tickets_repo,
};

mod embedded_web {
    include!(concat!(env!("OUT_DIR"), "/embedded_web.rs"));
}

pub fn build_router(ctx: Arc<AppContext>) -> Router {
    let api = Router::new()
        .route("/api/health", get(health_handler))
        .route("/api/bootstrap", get(bootstrap_handler))
        .route("/api/media", post(upload_media_handler))
        .route("/api/media/{id}", get(get_media_handler))
        .route(
            "/api/messages",
            get(list_messages_handler).post(post_message_handler),
        )
        .route("/api/messages/clear", post(clear_messages_handler))
        .route("/api/messages/{id}", patch(edit_message_handler))
        .route("/api/messages/{id}/retract", post(retract_message_handler))
        .route("/api/injections", get(list_injections_handler))
        .route("/api/tmux/panes", get(list_tmux_panes_handler))
        .route("/api/agents", get(list_agents_handler))
        .route("/api/agents/register", post(register_agent_handler))
        .route("/api/agents/spawn", post(spawn_agent_handler))
        .route("/api/agents/{name}", get(get_agent_handler))
        .route(
            "/api/agents/{name}/unregister",
            post(unregister_agent_handler),
        )
        .route(
            "/api/agents/{name}/messages",
            get(list_agent_messages_handler),
        )
        .route(
            "/api/agents/{name}/terminal",
            get(get_terminal_snapshot_handler),
        )
        .route(
            "/api/agents/{name}/terminal/input",
            post(terminal_input_handler),
        )
        .route("/api/agents/{name}/notify", post(notify_agent_handler))
        .route(
            "/api/tickets",
            get(list_tickets_handler).post(create_ticket_handler),
        )
        .route(
            "/api/tickets/{id}",
            get(get_ticket_handler).patch(patch_ticket_handler),
        )
        .route(
            "/api/tickets/{id}/comments",
            post(post_ticket_comment_handler),
        )
        .route(
            "/api/tickets/{id}/investigations/{task_id}/approve",
            post(approve_investigation_handler),
        )
        .route(
            "/api/tickets/{id}/investigations/{task_id}/verdict",
            post(verdict_investigation_handler),
        )
        .route("/api/tickets/{id}/plan/draft", put(save_plan_draft_handler))
        .route("/api/tickets/{id}/plan/submit", post(submit_plan_handler))
        .route(
            "/api/tickets/{id}/plan/comments",
            post(post_plan_comment_handler),
        )
        .route("/api/tickets/{id}/plan/forward", post(forward_plan_handler))
        .route("/api/tickets/{id}/plan/diff", get(diff_plan_handler))
        .route(
            "/api/tickets/{id}/assignments",
            post(create_assignment_handler),
        )
        .route(
            "/api/assignments/{id}/retry",
            post(retry_assignment_handler),
        )
        .route(
            "/api/assignments/{id}/diff",
            get(get_assignment_diff_handler),
        )
        .route("/api/tickets/{id}/reviews", post(post_review_handler))
        .route("/api/approvals", get(list_approvals_handler))
        .route("/api/approvals/{id}/decide", post(decide_approval_handler))
        .route("/api/evidence", get(list_evidence_handler))
        .route("/api/logs", post(post_frontend_log_handler))
        .route("/api/ws", get(ws_handler))
        .with_state(Arc::clone(&ctx))
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http());

    let configured_dir = ctx.config.server.serve_static_dir.trim();
    if configured_dir != "web/dist" {
        let static_dir = ctx.project_root.join(configured_dir);
        if static_dir.join("index.html").exists() {
            let index = static_dir.join("index.html");
            return api.fallback_service(
                ServeDir::new(static_dir).not_found_service(ServeFile::new(index)),
            );
        }
    }

    api.fallback(serve_embedded_web)
}

async fn serve_embedded_web(method: Method, uri: Uri) -> Response {
    if method != Method::GET && method != Method::HEAD {
        warn!(%method, path = %uri.path(), "web.fallback.method_not_allowed");
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }

    let trimmed = uri.path().trim_start_matches('/');
    if trimmed == "api" || trimmed.starts_with("api/") {
        warn!(path = %uri.path(), "web.api.not_found");
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": { "code": "not_found", "message": "unknown API route" } })),
        )
            .into_response();
    }

    let candidate = if trimmed.is_empty() {
        "index.html"
    } else {
        trimmed
    };

    let (asset_path, mime, bytes) = if let Some((mime, bytes)) = embedded_web::get(candidate) {
        (candidate, mime, bytes)
    } else if candidate.starts_with("assets/") {
        warn!(path = %uri.path(), "web.asset.not_found");
        return StatusCode::NOT_FOUND.into_response();
    } else if let Some((mime, bytes)) = embedded_web::get("index.html") {
        ("index.html", mime, bytes)
    } else {
        warn!(path = %uri.path(), "web.index.missing");
        return StatusCode::NOT_FOUND.into_response();
    };

    let cache_control = if asset_path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };

    let body = if method == Method::HEAD {
        Body::empty()
    } else {
        Body::from(bytes)
    };

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .header(header::CACHE_CONTROL, cache_control)
        .body(body)
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

async fn health_handler(State(ctx): State<Arc<AppContext>>) -> impl IntoResponse {
    match ctx.daemon_status().await {
        Ok(val) => (StatusCode::OK, Json(json!({ "data": val }))),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": { "code": e.code(), "message": e.to_string() } })),
        ),
    }
}

async fn bootstrap_handler(State(ctx): State<Arc<AppContext>>) -> impl IntoResponse {
    let agents_val = ctx.list_agents_summary().await;
    let res = ctx
        .db
        .run(|conn| {
            let tickets = tickets_repo::list_tickets(conn, None)?;
            let messages = messages_repo::list_recent_messages(conn, None, 50)?;
            let approvals = approvals_repo::list_pending_approvals(conn)?;
            let latest_seq: i64 = conn
                .query_row("SELECT COALESCE(MAX(seq), 0) FROM stream_events", [], |r| {
                    r.get(0)
                })
                .unwrap_or(0);
            Ok((tickets, messages, approvals, latest_seq))
        })
        .await;
    match (agents_val, res) {
        (Ok(ag), Ok((tickets, messages, approvals, latest_seq))) => (
            StatusCode::OK,
            Json(json!({
                "data": {
                    "agents": ag.get("agents").cloned().unwrap_or(json!([])),
                    "tickets": tickets,
                    "recent_messages": messages,
                    "pending_approvals": approvals,
                    "latest_seq": latest_seq,
                }
            })),
        ),
        (_, Err(e)) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": { "code": "INTERNAL", "message": e.to_string() } })),
        ),
        (Err(e), _) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": { "code": e.code(), "message": e.to_string() } })),
        ),
    }
}

async fn upload_media_handler(
    State(ctx): State<Arc<AppContext>>,
    mut multipart: Multipart,
) -> impl IntoResponse {
    if let Ok(Some(field)) = multipart.next_field().await {
        let filename = field.file_name().map(str::to_string);
        let content_type = field.content_type().map(str::to_string);
        let Ok(bytes) = field.bytes().await else {
            return (
                StatusCode::BAD_REQUEST,
                Json(
                    json!({ "error": { "code": "INVALID_INPUT", "message": "failed reading upload bytes" } }),
                ),
            );
        };
        let stored = match media::store_media(
            &ctx.raven_dir,
            &ctx.config.media,
            &bytes,
            filename.as_deref(),
            content_type.as_deref(),
        ) {
            Ok(s) => s,
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": { "code": "INVALID_INPUT", "message": e.to_string() } })),
                );
            }
        };

        let rec = messages_repo::AttachmentRecord {
            id: stored.attachment_id.clone(),
            sha256: stored.sha256.clone(),
            original_filename: filename.unwrap_or_else(|| format!("upload.{}", stored.extension)),
            mime_type: stored.mime_type.clone(),
            extension: stored.extension.clone(),
            size_bytes: stored.size_bytes as i64,
            storage_rel_path: stored.rel_path.clone(),
            uploaded_by: "human".to_string(),
            created_at: agents_repo::now_utc(),
        };
        let _ = ctx
            .db
            .run({
                let rec = rec.clone();
                move |conn| messages_repo::insert_attachment(conn, &rec)
            })
            .await;

        return (
            StatusCode::OK,
            Json(json!({
                "data": {
                    "attachment_id": rec.id,
                    "original_filename": rec.original_filename,
                    "mime_type": rec.mime_type,
                    "size_bytes": rec.size_bytes,
                    "url": format!("/api/media/{}", rec.id),
                }
            })),
        );
    }

    (
        StatusCode::BAD_REQUEST,
        Json(
            json!({ "error": { "code": "INVALID_INPUT", "message": "missing multipart file field" } }),
        ),
    )
}

async fn get_media_handler(
    State(ctx): State<Arc<AppContext>>,
    AxumPath(id): AxumPath<String>,
) -> impl IntoResponse {
    let Ok(Some(rec)) = ctx
        .db
        .run(move |conn| messages_repo::get_attachment(conn, &id))
        .await
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let path = media::resolve_media_path(&ctx.raven_dir, &rec.storage_rel_path);
    match tokio::fs::read(&path).await {
        Ok(bytes) => (
            StatusCode::OK,
            [
                ("content-type", rec.mime_type.as_str()),
                ("cache-control", "public, max-age=31536000, immutable"),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

#[derive(Deserialize)]
struct MessagesQuery {
    before_id: Option<i64>,
    limit: Option<i64>,
}

async fn list_messages_handler(
    State(ctx): State<Arc<AppContext>>,
    Query(q): Query<MessagesQuery>,
) -> impl IntoResponse {
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let before_id = q.before_id;
    match ctx
        .db
        .run(move |conn| messages_repo::list_recent_messages(conn, before_id, limit))
        .await
    {
        Ok(msgs) => (
            StatusCode::OK,
            Json(json!({ "data": { "messages": msgs, "has_more": msgs.len() as i64 >= limit } })),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": { "code": "INTERNAL", "message": e.to_string() } })),
        ),
    }
}

#[derive(Deserialize)]
struct PostMessageBody {
    raw_text: String,
    #[serde(rename = "abstract")]
    abstract_text: Option<String>,
    ticket_id: Option<i64>,
    reply_to_id: Option<i64>,
    attachments: Option<Vec<String>>,
    priority: Option<String>,
}

async fn post_message_handler(
    State(ctx): State<Arc<AppContext>>,
    Json(body): Json<PostMessageBody>,
) -> impl IntoResponse {
    match ctx
        .send_human_composer(
            &body.raw_text,
            body.abstract_text.as_deref(),
            body.ticket_id,
            body.reply_to_id,
            body.attachments.unwrap_or_default(),
            body.priority.as_deref(),
        )
        .await
    {
        Ok(data) => (StatusCode::OK, Json(json!({ "data": data }))),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": e.code(), "message": e.to_string() } })),
        ),
    }
}

#[derive(Deserialize)]
struct EditMessageBody {
    #[serde(rename = "abstract")]
    abstract_text: Option<String>,
    body: Option<String>,
    priority: Option<String>,
}

async fn edit_message_handler(
    State(ctx): State<Arc<AppContext>>,
    AxumPath(id): AxumPath<i64>,
    Json(body): Json<EditMessageBody>,
) -> impl IntoResponse {
    match ctx
        .edit_human_message(id, body.abstract_text, body.body, body.priority)
        .await
    {
        Ok(data) => (StatusCode::OK, Json(json!({ "data": data }))),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": e.code(), "message": e.to_string() } })),
        ),
    }
}

async fn retract_message_handler(
    State(ctx): State<Arc<AppContext>>,
    AxumPath(id): AxumPath<i64>,
) -> impl IntoResponse {
    match ctx
        .db
        .transaction(move |conn| {
            let Some(msg) = messages_repo::retract_message(conn, id)? else {
                return Ok(None);
            };
            let ev = events_repo::append_stream_event(
                conn,
                "message.retracted",
                "message",
                &id.to_string(),
                &json!({ "message": msg }).to_string(),
            )?;
            Ok(Some((msg, ev)))
        })
        .await
    {
        Ok(Some((msg, ev))) => {
            ctx.emit_broadcast(
                ev.seq,
                &ev.event_type,
                ev.created_at,
                serde_json::from_str(&ev.payload_json).unwrap_or(Value::Null),
            );
            (StatusCode::OK, Json(json!({ "data": { "message": msg } })))
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": { "code": "NOT_FOUND", "message": "message not found" } })),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": { "code": "INTERNAL", "message": e.to_string() } })),
        ),
    }
}

#[derive(Deserialize)]
struct InjectionsQuery {
    agent: Option<String>,
    limit: Option<i64>,
}

async fn list_injections_handler(
    State(ctx): State<Arc<AppContext>>,
    Query(q): Query<InjectionsQuery>,
) -> impl IntoResponse {
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    match ctx
        .db
        .run(move |conn| messages_repo::list_terminal_injections(conn, q.agent.as_deref(), limit))
        .await
    {
        Ok(injections) => (
            StatusCode::OK,
            Json(json!({ "data": { "injections": injections } })),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": { "code": "INTERNAL", "message": e.to_string() } })),
        ),
    }
}

async fn list_agents_handler(State(ctx): State<Arc<AppContext>>) -> impl IntoResponse {
    match ctx.list_agents_summary().await {
        Ok(data) => (StatusCode::OK, Json(json!({ "data": data }))),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": { "code": e.code(), "message": e.to_string() } })),
        ),
    }
}

async fn clear_messages_handler(State(ctx): State<Arc<AppContext>>) -> impl IntoResponse {
    let res = ctx
        .db
        .transaction(|conn| {
            let deleted = messages_repo::clear_all_messages(conn)?;
            let ev = events_repo::append_stream_event(
                conn,
                "messages.cleared",
                "message",
                "all",
                &json!({ "deleted": deleted }).to_string(),
            )?;
            Ok((deleted, ev))
        })
        .await;
    match res {
        Ok((deleted, ev)) => {
            ctx.emit_broadcast(
                ev.seq,
                &ev.event_type,
                ev.created_at,
                serde_json::from_str(&ev.payload_json).unwrap_or(Value::Null),
            );
            info!(deleted, "web.messages.cleared");
            (StatusCode::OK, Json(json!({ "data": { "deleted": deleted } })))
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": { "code": "INTERNAL", "message": e.to_string() } })),
        ),
    }
}

async fn list_tmux_panes_handler(State(ctx): State<Arc<AppContext>>) -> impl IntoResponse {
    let panes = match ctx.runtime.list_all_panes().await {
        Ok(p) => p,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": { "code": "RUNTIME_ERROR", "message": e.to_string() } })),
            );
        }
    };
    let registered = ctx
        .db
        .run(|conn| {
            let agents = agents_repo::list_agents(conn)?;
            let sessions = agents_repo::list_runtime_sessions(conn)?;
            Ok((agents, sessions))
        })
        .await
        .unwrap_or_default();

    let rows: Vec<Value> = panes
        .into_iter()
        .map(|p| {
            let reg_agent = registered
                .1
                .iter()
                .find(|s| s.tmux_pane_id == p.pane_id)
                .and_then(|s| registered.0.iter().find(|a| a.id == s.agent_id))
                .map(|a| a.name.clone());
            json!({
                "pane_id": p.pane_id,
                "session_name": p.session_name,
                "window_index": p.window_index,
                "pane_index": p.pane_index,
                "tmux_target": p.target(),
                "current_command": p.current_command,
                "pane_active": p.pane_active,
                "registered_agent_name": reg_agent,
            })
        })
        .collect();
    (StatusCode::OK, Json(json!({ "data": { "panes": rows } })))
}

fn persist_agent_token(raven_dir: &std::path::Path, name: &str, token: &str) {
    let tokens_dir = raven_dir.join("tokens");
    if std::fs::create_dir_all(&tokens_dir).is_ok() {
        let token_path = tokens_dir.join(format!("{name}.token"));
        if std::fs::write(&token_path, token).is_ok() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&token_path, std::fs::Permissions::from_mode(0o600));
            }
        }
    }
}

#[derive(Deserialize)]
struct RegisterAgentBody {
    name: String,
    role: Option<String>,
    tier: Option<String>,
    cli_type: Option<String>,
    pane_id: String,
}

async fn register_agent_handler(
    State(ctx): State<Arc<AppContext>>,
    Json(body): Json<RegisterAgentBody>,
) -> impl IntoResponse {
    let tier = body.tier.unwrap_or_else(|| "light".to_string());
    let params = json!({
        "name": body.name,
        "role": body.role.unwrap_or_else(|| "coder".to_string()),
        "tier": tier,
        "requires_approval": tier == "heavy",
        "cli_type": body.cli_type.unwrap_or_else(|| "custom".to_string()),
        "pane_id": body.pane_id,
    });
    match ctx.register_agent(params).await {
        Ok(val) => {
            if let Some(token) = val.get("auth_token").and_then(|v| v.as_str()) {
                persist_agent_token(&ctx.raven_dir, &body.name, token);
            }
            (StatusCode::OK, Json(json!({ "data": val })))
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": e.code(), "message": e.to_string() } })),
        ),
    }
}

#[derive(Deserialize)]
struct SpawnAgentBody {
    name: String,
    role: Option<String>,
    tier: Option<String>,
    cli_type: Option<String>,
    session_name: Option<String>,
    command: Option<String>,
}

async fn spawn_agent_handler(
    State(ctx): State<Arc<AppContext>>,
    Json(body): Json<SpawnAgentBody>,
) -> impl IntoResponse {
    let pane = match ctx
        .runtime
        .spawn_window(
            body.session_name.as_deref(),
            &body.name,
            &ctx.project_root,
            body.command.as_deref(),
        )
        .await
    {
        Ok(p) => p,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": { "code": "RUNTIME_ERROR", "message": e.to_string() } })),
            );
        }
    };

    let tier = body.tier.unwrap_or_else(|| "light".to_string());
    let params = json!({
        "name": body.name,
        "role": body.role.unwrap_or_else(|| "coder".to_string()),
        "tier": tier,
        "requires_approval": tier == "heavy",
        "cli_type": body.cli_type.unwrap_or_else(|| "custom".to_string()),
        "pane_id": pane.pane_id,
    });
    match ctx.register_agent(params).await {
        Ok(val) => {
            if let Some(token) = val.get("auth_token").and_then(|v| v.as_str()) {
                persist_agent_token(&ctx.raven_dir, &body.name, token);
            }
            (StatusCode::OK, Json(json!({ "data": val })))
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": e.code(), "message": e.to_string() } })),
        ),
    }
}

#[derive(Deserialize)]
struct UnregisterBody {
    remove: Option<bool>,
}

async fn unregister_agent_handler(
    State(ctx): State<Arc<AppContext>>,
    AxumPath(name): AxumPath<String>,
    body: Option<Json<UnregisterBody>>,
) -> impl IntoResponse {
    let remove = body.and_then(|b| b.0.remove).unwrap_or(false);
    match ctx
        .unregister_agent(json!({ "name": name, "remove": remove }))
        .await
    {
        Ok(val) => (StatusCode::OK, Json(json!({ "data": val }))),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": e.code(), "message": e.to_string() } })),
        ),
    }
}

async fn get_agent_handler(
    State(ctx): State<Arc<AppContext>>,
    AxumPath(name): AxumPath<String>,
) -> impl IntoResponse {
    match ctx.get_agent_detail(&name).await {
        Ok(data) => (StatusCode::OK, Json(json!({ "data": data }))),
        Err(e) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": { "code": e.code(), "message": e.to_string() } })),
        ),
    }
}

#[derive(Deserialize)]
struct AgentMsgsQuery {
    view: Option<String>,
    before_id: Option<i64>,
    limit: Option<i64>,
}

async fn list_agent_messages_handler(
    State(ctx): State<Arc<AppContext>>,
    AxumPath(name): AxumPath<String>,
    Query(q): Query<AgentMsgsQuery>,
) -> impl IntoResponse {
    let view = q.view.unwrap_or_else(|| "inbox".to_string());
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let before_id = q.before_id;
    match ctx
        .db
        .run(move |conn| {
            let Some(agent) = agents_repo::get_agent_by_name(conn, &name)? else {
                return Ok(None);
            };
            let msgs = messages_repo::list_agent_messages_virtual(
                conn,
                &agent.id,
                &agent.name,
                &view,
                before_id,
                limit,
            )?;
            Ok(Some(msgs))
        })
        .await
    {
        Ok(Some(msgs)) => (
            StatusCode::OK,
            Json(json!({ "data": { "messages": msgs, "has_more": msgs.len() as i64 >= limit } })),
        ),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": { "code": "NOT_FOUND", "message": "agent not found" } })),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": { "code": "INTERNAL", "message": e.to_string() } })),
        ),
    }
}

async fn get_terminal_snapshot_handler(
    State(ctx): State<Arc<AppContext>>,
    AxumPath(name): AxumPath<String>,
) -> impl IntoResponse {
    let sess = ctx
        .db
        .run(move |conn| {
            let agent = agents_repo::get_agent_by_name(conn, &name)?;
            match agent {
                Some(a) => agents_repo::get_runtime_session_by_agent_id(conn, &a.id),
                None => Ok(None),
            }
        })
        .await;
    let Ok(Some(sess)) = sess else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": { "code": "NOT_FOUND", "message": "agent session not found" } })),
        );
    };
    let snap = ctx
        .runtime
        .capture_pane(
            &sess.tmux_pane_id,
            ctx.config.tmux.capture_scrollback_lines as usize,
            true,
        )
        .await
        .unwrap_or_default();
    let probe = ctx
        .runtime
        .inspect_pane_state(&sess.tmux_pane_id, "custom", None, false)
        .await
        .ok();
    (
        StatusCode::OK,
        Json(json!({
            "data": {
                "snapshot": snap,
                "runtime_state": sess.runtime_state,
                "can_inject": probe.map(|p| p.can_inject_direct).unwrap_or(false),
                "tmux_target": sess.tmux_target,
            }
        })),
    )
}

#[derive(Deserialize)]
struct TerminalInputBody {
    text: String,
    confirm_unlocked: Option<bool>,
}

async fn terminal_input_handler(
    State(ctx): State<Arc<AppContext>>,
    AxumPath(name): AxumPath<String>,
    Json(body): Json<TerminalInputBody>,
) -> impl IntoResponse {
    if body.confirm_unlocked != Some(true) {
        return (
            StatusCode::FORBIDDEN,
            Json(
                json!({ "error": { "code": "FORBIDDEN", "message": "interactive input must be unlocked first" } }),
            ),
        );
    }
    match ctx.inject_terminal_to_agent(&name, &body.text).await {
        Ok(data) => (StatusCode::OK, Json(json!({ "data": data }))),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": e.code(), "message": e.to_string() } })),
        ),
    }
}

async fn notify_agent_handler(
    State(ctx): State<Arc<AppContext>>,
    AxumPath(name): AxumPath<String>,
) -> impl IntoResponse {
    let res = ctx
        .db
        .transaction(move |conn| {
            let Some(agent) = agents_repo::get_agent_by_name(conn, &name)? else {
                return Ok(false);
            };
            let coalesce = format!("wake:{}", agent.id);
            events_repo::enqueue_pending_event(
                conn,
                "dispatch_wake",
                Some(&coalesce),
                &json!({ "agent_id": agent.id, "agent_name": agent.name }).to_string(),
            )?;
            Ok(true)
        })
        .await;
    match res {
        Ok(true) => {
            ctx.dispatcher_wake.notify_one();
            (StatusCode::OK, Json(json!({ "data": { "queued": true } })))
        }
        _ => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": { "code": "NOT_FOUND", "message": "agent not found" } })),
        ),
    }
}

async fn list_tickets_handler(State(ctx): State<Arc<AppContext>>) -> impl IntoResponse {
    match ctx
        .db
        .run(|conn| tickets_repo::list_tickets(conn, None))
        .await
    {
        Ok(tickets) => (
            StatusCode::OK,
            Json(json!({ "data": { "tickets": tickets } })),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": { "code": "INTERNAL", "message": e.to_string() } })),
        ),
    }
}

#[derive(Deserialize)]
struct CreateTicketBody {
    title: String,
    description: String,
    priority: Option<String>,
    acceptance_criteria: Option<Vec<String>>,
    labels: Option<Vec<String>>,
    deadline_at: Option<String>,
}

async fn create_ticket_handler(
    State(ctx): State<Arc<AppContext>>,
    Json(body): Json<CreateTicketBody>,
) -> impl IntoResponse {
    let priority = body.priority.unwrap_or_else(|| "normal".to_string());
    let criteria: Vec<AcceptanceCriterion> = body
        .acceptance_criteria
        .unwrap_or_default()
        .into_iter()
        .map(|text| AcceptanceCriterion {
            id: uuid::Uuid::new_v4().to_string(),
            text,
            done: false,
        })
        .collect();
    let criteria_json = serde_json::to_string(&criteria).unwrap_or_else(|_| "[]".into());
    let labels_json =
        serde_json::to_string(&body.labels.unwrap_or_default()).unwrap_or_else(|_| "[]".into());
    let deadline = body.deadline_at;

    match ctx
        .db
        .transaction(move |conn| {
            let t = tickets_repo::create_ticket(
                conn,
                &body.title,
                &body.description,
                &criteria_json,
                &labels_json,
                &priority,
                "human",
                deadline.as_deref(),
            )?;
            tickets_repo::append_ticket_history(
                conn,
                t.id,
                "human",
                "created",
                None,
                Some("open"),
                "{}",
            )?;
            let ev = events_repo::append_stream_event(
                conn,
                "ticket.created",
                "ticket",
                &t.id.to_string(),
                &json!({ "ticket": t }).to_string(),
            )?;
            Ok((t, ev))
        })
        .await
    {
        Ok((t, ev)) => {
            ctx.emit_broadcast(
                ev.seq,
                &ev.event_type,
                ev.created_at,
                serde_json::from_str(&ev.payload_json).unwrap_or(Value::Null),
            );
            (StatusCode::OK, Json(json!({ "data": { "ticket": t } })))
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": "INVALID_INPUT", "message": e.to_string() } })),
        ),
    }
}

async fn get_ticket_handler(
    State(ctx): State<Arc<AppContext>>,
    AxumPath(id): AxumPath<i64>,
) -> impl IntoResponse {
    match ctx.get_ticket_full(id).await {
        Ok(data) => (StatusCode::OK, Json(json!({ "data": data }))),
        Err(e) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": { "code": e.code(), "message": e.to_string() } })),
        ),
    }
}

#[derive(Deserialize)]
struct PatchTicketBody {
    status: Option<String>,
    priority: Option<String>,
    labels: Option<Vec<String>>,
    acceptance_criteria: Option<Vec<AcceptanceCriterion>>,
    deadline_at: Option<String>,
}

async fn patch_ticket_handler(
    State(ctx): State<Arc<AppContext>>,
    AxumPath(id): AxumPath<i64>,
    Json(body): Json<PatchTicketBody>,
) -> impl IntoResponse {
    let existing = match ctx
        .db
        .run(move |conn| tickets_repo::get_ticket(conn, id))
        .await
    {
        Ok(Some(t)) => t,
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": { "code": "NOT_FOUND", "message": "ticket not found" } })),
            );
        }
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": { "code": "INTERNAL", "message": e.to_string() } })),
            );
        }
    };

    if let Some(ref ns) = body.status {
        let Some(from) = TicketStatus::parse(&existing.status) else {
            return (
                StatusCode::BAD_REQUEST,
                Json(
                    json!({ "error": { "code": "INVALID_TRANSITION", "message": "corrupt status" } }),
                ),
            );
        };
        let Some(to) = TicketStatus::parse(ns) else {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": { "code": "INVALID_INPUT", "message": "unknown status" } })),
            );
        };
        if let Err(e) = validate_ticket_transition(from, to, "human") {
            return (
                StatusCode::BAD_REQUEST,
                Json(
                    json!({ "error": { "code": "INVALID_TRANSITION", "message": e.to_string() } }),
                ),
            );
        }
    }

    let labels_json = body
        .labels
        .map(|l| serde_json::to_string(&l).unwrap_or_default());
    let criteria_json = body
        .acceptance_criteria
        .map(|c| serde_json::to_string(&c).unwrap_or_default());
    let next_status = body.status;
    let priority = body.priority;
    let deadline = body.deadline_at;

    let res = ctx
        .db
        .transaction(move |conn| {
            let now = agents_repo::now_utc();
            if let Some(ref ns) = next_status {
                let prev = if ns == "blocked" {
                    Some(existing.status.as_str())
                } else {
                    None
                };
                conn.execute(
                    "UPDATE tickets SET status = ?1, previous_status = COALESCE(?2, previous_status), updated_at = ?3 WHERE id = ?4",
                    rusqlite::params![ns, prev, now, id],
                )?;
                tickets_repo::append_ticket_history(
                    conn,
                    id,
                    "human",
                    "status_changed",
                    Some(&existing.status),
                    Some(ns),
                    "{}",
                )?;
            }
            conn.execute(
                "UPDATE tickets
                 SET priority = COALESCE(?1, priority),
                     labels_json = COALESCE(?2, labels_json),
                     acceptance_criteria_json = COALESCE(?3, acceptance_criteria_json),
                     deadline_at = COALESCE(?4, deadline_at),
                     updated_at = ?5
                 WHERE id = ?6",
                rusqlite::params![priority, labels_json, criteria_json, deadline, now, id],
            )?;
            let ev = events_repo::append_stream_event(
                conn,
                "ticket.updated",
                "ticket",
                &id.to_string(),
                &json!({ "ticket_id": id }).to_string(),
            )?;
            Ok(ev)
        })
        .await;

    match res {
        Ok(ev) => {
            ctx.emit_broadcast(
                ev.seq,
                &ev.event_type,
                ev.created_at,
                serde_json::from_str(&ev.payload_json).unwrap_or(Value::Null),
            );
            match ctx.get_ticket_full(id).await {
                Ok(full) => (StatusCode::OK, Json(json!({ "data": full }))),
                Err(e) => (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": { "code": e.code(), "message": e.to_string() } })),
                ),
            }
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": { "code": "INTERNAL", "message": e.to_string() } })),
        ),
    }
}

#[derive(Deserialize)]
struct CommentBody {
    body: String,
}

async fn post_ticket_comment_handler(
    State(ctx): State<Arc<AppContext>>,
    AxumPath(id): AxumPath<i64>,
    Json(body): Json<CommentBody>,
) -> impl IntoResponse {
    match ctx
        .db
        .run(move |conn| tickets_repo::add_ticket_comment(conn, id, "human", &body.body))
        .await
    {
        Ok(cid) => (
            StatusCode::OK,
            Json(json!({ "data": { "comment_id": cid } })),
        ),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": "INVALID_INPUT", "message": e.to_string() } })),
        ),
    }
}

#[derive(Deserialize)]
struct ApproveInvestigationBody {
    scope_prompt: Option<String>,
}

async fn approve_investigation_handler(
    State(ctx): State<Arc<AppContext>>,
    AxumPath((id, task_id)): AxumPath<(i64, i64)>,
    Json(body): Json<ApproveInvestigationBody>,
) -> impl IntoResponse {
    match ctx
        .db
        .transaction(move |conn| {
            tickets_repo::approve_investigation_task(conn, task_id, body.scope_prompt.as_deref())?;
            let now = agents_repo::now_utc();
            conn.execute(
                "UPDATE tickets SET status = 'investigating', updated_at = ?1 WHERE id = ?2",
                rusqlite::params![now, id],
            )?;
            Ok(())
        })
        .await
    {
        Ok(()) => (
            StatusCode::OK,
            Json(json!({ "data": { "task_id": task_id, "status": "approved" } })),
        ),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": "INVALID_INPUT", "message": e.to_string() } })),
        ),
    }
}

#[derive(Deserialize)]
struct VerdictBody {
    verdict: String,
    reasoning: String,
    failed_criteria: Option<Vec<String>>,
}

async fn verdict_investigation_handler(
    State(ctx): State<Arc<AppContext>>,
    AxumPath((id, task_id)): AxumPath<(i64, i64)>,
    Json(body): Json<VerdictBody>,
) -> impl IntoResponse {
    let failed_json = serde_json::to_string(&body.failed_criteria.unwrap_or_default())
        .unwrap_or_else(|_| "[]".into());
    let next_status = if body.verdict == "needs_deeper_layer" {
        "investigating"
    } else {
        "planning"
    };
    match ctx
        .db
        .transaction(move |conn| {
            tickets_repo::record_investigation_verdict(
                conn,
                task_id,
                None,
                None,
                &body.verdict,
                &body.reasoning,
                &failed_json,
            )?;
            let now = agents_repo::now_utc();
            conn.execute(
                "UPDATE tickets SET status = ?1, updated_at = ?2 WHERE id = ?3",
                rusqlite::params![next_status, now, id],
            )?;
            Ok(())
        })
        .await
    {
        Ok(()) => (
            StatusCode::OK,
            Json(json!({ "data": { "ticket_status": next_status } })),
        ),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": "INVALID_INPUT", "message": e.to_string() } })),
        ),
    }
}

#[derive(Deserialize)]
struct PlanDraftBody {
    markdown_body: String,
    structured_json: Option<Value>,
}

async fn save_plan_draft_handler(
    State(ctx): State<Arc<AppContext>>,
    AxumPath(id): AxumPath<i64>,
    Json(body): Json<PlanDraftBody>,
) -> impl IntoResponse {
    let structured = body
        .structured_json
        .map(|v| v.to_string())
        .unwrap_or_else(|| "{}".into());
    match ctx
        .db
        .run(move |conn| {
            tickets_repo::save_plan_draft(conn, id, "human", &body.markdown_body, &structured)
        })
        .await
    {
        Ok((plan_id, version)) => (
            StatusCode::OK,
            Json(json!({ "data": { "plan_id": plan_id, "version": version, "status": "draft" } })),
        ),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": "INVALID_INPUT", "message": e.to_string() } })),
        ),
    }
}

async fn submit_plan_handler(
    State(ctx): State<Arc<AppContext>>,
    AxumPath(id): AxumPath<i64>,
) -> impl IntoResponse {
    let res = ctx
        .db
        .transaction(move |conn| {
            let (pid, ver): (i64, i64) = conn.query_row(
                "SELECT id, active_version FROM plans WHERE ticket_id = ?1",
                rusqlite::params![id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let now = agents_repo::now_utc();
            conn.execute(
                "UPDATE plan_versions SET status = 'submitted' WHERE plan_id = ?1 AND version = ?2",
                rusqlite::params![pid, ver],
            )?;
            conn.execute(
                "UPDATE tickets SET status = 'awaiting_plan_approval', updated_at = ?1 WHERE id = ?2",
                rusqlite::params![now, id],
            )?;
            let req = approvals_repo::create_approval_request(
                conn,
                "plan_execution",
                "plan_version",
                &pid.to_string(),
                Some(ver),
                "human",
                &format!("Approve plan v{ver} for ticket #{id}"),
                &json!({ "ticket_id": id, "plan_id": pid, "version": ver }).to_string(),
            )?;
            Ok(req)
        })
        .await;
    match res {
        Ok(req) => (
            StatusCode::OK,
            Json(
                json!({ "data": { "approval_request": req, "ticket_status": "awaiting_plan_approval" } }),
            ),
        ),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": "INVALID_INPUT", "message": e.to_string() } })),
        ),
    }
}

#[derive(Deserialize)]
struct PlanCommentBody {
    plan_version_id: i64,
    section_key: Option<String>,
    line_number: Option<i64>,
    comment_text: String,
}

async fn post_plan_comment_handler(
    State(ctx): State<Arc<AppContext>>,
    AxumPath(_id): AxumPath<i64>,
    Json(body): Json<PlanCommentBody>,
) -> impl IntoResponse {
    match ctx
        .db
        .run(move |conn| {
            tickets_repo::add_plan_comment(
                conn,
                body.plan_version_id,
                "human",
                body.section_key.as_deref(),
                body.line_number,
                &body.comment_text,
            )
        })
        .await
    {
        Ok(cid) => (
            StatusCode::OK,
            Json(json!({ "data": { "comment_id": cid } })),
        ),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": "INVALID_INPUT", "message": e.to_string() } })),
        ),
    }
}

#[derive(Deserialize)]
struct ForwardPlanBody {
    receivers: Vec<String>,
    note: String,
    version: i64,
}

async fn forward_plan_handler(
    State(ctx): State<Arc<AppContext>>,
    AxumPath(id): AxumPath<i64>,
    Json(body): Json<ForwardPlanBody>,
) -> impl IntoResponse {
    let mentions = body
        .receivers
        .iter()
        .map(|r| format!("@{}", r.trim_start_matches('@')))
        .collect::<Vec<_>>()
        .join(" ");
    let raw = format!(
        "{mentions} [Ticket #{id} · Plan v{}]\n{}",
        body.version, body.note
    );
    match ctx
        .send_human_composer(
            &raw,
            Some(&format!("Plan v{} forwarded (#{id})", body.version)),
            Some(id),
            None,
            vec![],
            Some("high"),
        )
        .await
    {
        Ok(data) => (StatusCode::OK, Json(json!({ "data": data }))),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": e.code(), "message": e.to_string() } })),
        ),
    }
}

#[derive(Deserialize)]
struct DiffQuery {
    from: i64,
    to: i64,
}

async fn diff_plan_handler(
    State(ctx): State<Arc<AppContext>>,
    AxumPath(id): AxumPath<i64>,
    Query(q): Query<DiffQuery>,
) -> impl IntoResponse {
    match ctx
        .db
        .run(move |conn| {
            let from_md =
                tickets_repo::get_plan_version_markdown(conn, id, q.from)?.unwrap_or_default();
            let to_md =
                tickets_repo::get_plan_version_markdown(conn, id, q.to)?.unwrap_or_default();
            Ok((from_md, to_md))
        })
        .await
    {
        Ok((from_md, to_md)) => (
            StatusCode::OK,
            Json(json!({
                "data": {
                    "from_version": q.from,
                    "to_version": q.to,
                    "from_markdown": from_md,
                    "to_markdown": to_md,
                }
            })),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": { "code": "INTERNAL", "message": e.to_string() } })),
        ),
    }
}

#[derive(Deserialize)]
struct CreateAssignmentBody {
    agent_name: String,
    subtask_title: String,
    prompt: String,
}

async fn create_assignment_handler(
    State(ctx): State<Arc<AppContext>>,
    AxumPath(id): AxumPath<i64>,
    Json(body): Json<CreateAssignmentBody>,
) -> impl IntoResponse {
    let res = ctx
        .db
        .transaction(move |conn| {
            let Some(agent) = agents_repo::get_agent_by_name(conn, &body.agent_name)? else {
                return Ok(None);
            };
            let aid = tickets_repo::create_assignment(
                conn,
                id,
                &agent.id,
                &body.subtask_title,
                &body.prompt,
                "ready",
            )?;
            events_repo::enqueue_pending_event(
                conn,
                "provision_worktree",
                None,
                &json!({ "ticket_id": id, "assignment_id": aid, "agent_id": agent.id }).to_string(),
            )?;
            Ok(Some(aid))
        })
        .await;
    match res {
        Ok(Some(aid)) => {
            ctx.dispatcher_wake.notify_one();
            (
                StatusCode::OK,
                Json(json!({ "data": { "assignment_id": aid, "status": "ready" } })),
            )
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": { "code": "NOT_FOUND", "message": "agent not found" } })),
        ),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": "INVALID_INPUT", "message": e.to_string() } })),
        ),
    }
}

#[derive(Deserialize)]
struct RetryBody {
    prompt_override: Option<String>,
}

async fn retry_assignment_handler(
    State(ctx): State<Arc<AppContext>>,
    AxumPath(id): AxumPath<i64>,
    Json(body): Json<RetryBody>,
) -> impl IntoResponse {
    match ctx
        .db
        .transaction(move |conn| {
            let agent_id: String = conn.query_row(
                "SELECT agent_id FROM assignments WHERE id = ?1",
                rusqlite::params![id],
                |r| r.get(0),
            )?;
            let now = agents_repo::now_utc();
            if let Some(p) = body.prompt_override {
                conn.execute(
                    "UPDATE assignments SET prompt = ?1, status = 'running', updated_at = ?2 WHERE id = ?3",
                    rusqlite::params![p, now, id],
                )?;
            } else {
                conn.execute(
                    "UPDATE assignments SET status = 'running', updated_at = ?1 WHERE id = ?2",
                    rusqlite::params![now, id],
                )?;
            }
            let (run_id, attempt) = tickets_repo::create_execution_run(conn, id, &agent_id)?;
            Ok((run_id, attempt))
        })
        .await
    {
        Ok((run_id, attempt)) => (
            StatusCode::OK,
            Json(json!({ "data": { "run_id": run_id, "attempt_num": attempt } })),
        ),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": "INVALID_INPUT", "message": e.to_string() } })),
        ),
    }
}

async fn get_assignment_diff_handler(
    State(ctx): State<Arc<AppContext>>,
    AxumPath(id): AxumPath<i64>,
) -> impl IntoResponse {
    let ws = ctx
        .db
        .run(move |conn| {
            let mut stmt = conn.prepare(
                "SELECT path, git_branch, base_commit FROM workspaces WHERE assignment_id = ?1",
            )?;
            let row = stmt
                .query_row(rusqlite::params![id], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                })
                .ok();
            Ok(row)
        })
        .await;
    let Ok(Some((path, branch, base_commit))) = ws else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": { "code": "NOT_FOUND", "message": "workspace not found" } })),
        );
    };
    match ctx
        .git
        .inspect_diff(&PathBuf::from(path), &base_commit)
        .await
    {
        Ok(diff) => (
            StatusCode::OK,
            Json(json!({
                "data": {
                    "branch": branch,
                    "base_commit": base_commit,
                    "files": diff.changed_files,
                    "unified_diff": diff.unified_diff,
                }
            })),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": { "code": "INTERNAL", "message": e.to_string() } })),
        ),
    }
}

#[derive(Deserialize)]
struct PostReviewBody {
    assignment_id: Option<i64>,
    decision: String,
    reasoning: String,
    failed_criteria: Option<Vec<String>>,
}

async fn post_review_handler(
    State(ctx): State<Arc<AppContext>>,
    AxumPath(id): AxumPath<i64>,
    Json(body): Json<PostReviewBody>,
) -> impl IntoResponse {
    let failed_json = serde_json::to_string(&body.failed_criteria.unwrap_or_default())
        .unwrap_or_else(|_| "[]".into());
    match ctx
        .db
        .run(move |conn| {
            tickets_repo::record_review(
                conn,
                id,
                body.assignment_id,
                "human",
                &body.decision,
                &body.reasoning,
                &failed_json,
                "[]",
            )
        })
        .await
    {
        Ok(rid) => (
            StatusCode::OK,
            Json(json!({ "data": { "review_id": rid } })),
        ),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": "INVALID_INPUT", "message": e.to_string() } })),
        ),
    }
}

async fn list_approvals_handler(State(ctx): State<Arc<AppContext>>) -> impl IntoResponse {
    match ctx
        .db
        .run(|conn| approvals_repo::list_pending_approvals(conn))
        .await
    {
        Ok(approvals) => (
            StatusCode::OK,
            Json(json!({ "data": { "approvals": approvals } })),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": { "code": "INTERNAL", "message": e.to_string() } })),
        ),
    }
}

#[derive(Deserialize)]
struct DecideApprovalBody {
    decision: String,
    note: Option<String>,
}

async fn decide_approval_handler(
    State(ctx): State<Arc<AppContext>>,
    AxumPath(id): AxumPath<i64>,
    Json(body): Json<DecideApprovalBody>,
) -> impl IntoResponse {
    match ctx.decide_approval(id, &body.decision, body.note).await {
        Ok(data) => (StatusCode::OK, Json(json!({ "data": data }))),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": e.code(), "message": e.to_string() } })),
        ),
    }
}

#[derive(Deserialize)]
struct EvidenceQuery {
    ticket_id: Option<i64>,
    event_type: Option<String>,
    limit: Option<i64>,
}

async fn list_evidence_handler(
    State(ctx): State<Arc<AppContext>>,
    Query(q): Query<EvidenceQuery>,
) -> impl IntoResponse {
    let limit = q.limit.unwrap_or(100).clamp(1, 500);
    match ctx
        .db
        .run(move |conn| {
            events_repo::list_evidence_events(
                conn,
                q.ticket_id,
                None,
                q.event_type.as_deref(),
                limit,
            )
        })
        .await
    {
        Ok(events) => (
            StatusCode::OK,
            Json(json!({ "data": { "events": events, "has_more": events.len() as i64 >= limit } })),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": { "code": "INTERNAL", "message": e.to_string() } })),
        ),
    }
}

#[derive(Deserialize)]
struct FrontendLogEntry {
    level: Option<String>,
    source: Option<String>,
    message: String,
    data: Option<Value>,
    timestamp: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum FrontendLogPayload {
    One(FrontendLogEntry),
    Many { entries: Vec<FrontendLogEntry> },
}

async fn post_frontend_log_handler(
    State(ctx): State<Arc<AppContext>>,
    Json(payload): Json<FrontendLogPayload>,
) -> impl IntoResponse {
    let entries = match payload {
        FrontendLogPayload::One(entry) => vec![entry],
        FrontendLogPayload::Many { entries } => entries,
    };
    if entries.len() > 200 {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": "INVALID_INPUT", "message": "too many log entries" } })),
        );
    }

    let log_dir = ctx.project_root.join("src").join("log");
    if let Err(e) = std::fs::create_dir_all(&log_dir) {
        warn!(error = %e, "frontend_log.mkdir_failed");
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": { "code": "INTERNAL", "message": e.to_string() } })),
        );
    }

    let path = log_dir.join("frontend.txt");
    let mut file = match std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        Ok(f) => f,
        Err(e) => {
            warn!(error = %e, "frontend_log.open_failed");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": { "code": "INTERNAL", "message": e.to_string() } })),
            );
        }
    };

    for entry in &entries {
        let ts = entry.timestamp.as_deref().unwrap_or("-");
        let level = entry.level.as_deref().unwrap_or("INFO");
        let source = entry.source.as_deref().unwrap_or("web");
        let msg = entry.message.replace(['\r', '\n'], " ");
        let extra = entry
            .data
            .as_ref()
            .map(|d| format!(" data={d}"))
            .unwrap_or_default();
        let _ = writeln!(file, "{ts} [{level}] [{source}] {msg}{extra}");
    }
    let _ = file.flush();

    (StatusCode::OK, Json(json!({ "data": { "written": entries.len() } })))
}

#[derive(Deserialize)]
struct WsQuery {
    after_seq: Option<i64>,
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(ctx): State<Arc<AppContext>>,
    Query(q): Query<WsQuery>,
) -> impl IntoResponse {
    info!(after_seq = ?q.after_seq, "ws.upgrade");
    ws.on_upgrade(move |socket| handle_ws(socket, ctx, q.after_seq))
}

async fn handle_ws(mut socket: WebSocket, ctx: Arc<AppContext>, after_seq: Option<i64>) {
    let mut rx = ctx.event_tx.subscribe();
    let mut watched_agents: HashSet<String> = HashSet::new();

    if let Some(seq) = after_seq {
        if let Ok((missed, latest_seq)) = ctx
            .db
            .run(move |conn| {
                let missed = events_repo::list_stream_events_after(conn, seq, 501)?;
                let latest: i64 = conn
                    .query_row("SELECT COALESCE(MAX(seq), 0) FROM stream_events", [], |r| {
                        r.get(0)
                    })
                    .unwrap_or(0);
                Ok((missed, latest))
            })
            .await
        {
            if missed.len() > 500 {
                warn!(after_seq = seq, latest_seq, "ws.resync_required");
                let frame = json!({
                    "seq": 0,
                    "event_type": "resync_required",
                    "timestamp": agents_repo::now_utc(),
                    "data": { "latest_seq": latest_seq },
                });
                let _ = socket.send(WsMessage::Text(frame.to_string().into())).await;
            } else {
                debug!(after_seq = seq, replayed = missed.len(), "ws.replay");
                for ev in missed {
                    let frame = json!({
                        "seq": ev.seq,
                        "event_type": ev.event_type,
                        "timestamp": ev.created_at,
                        "data": serde_json::from_str::<Value>(&ev.payload_json).unwrap_or(Value::Null),
                    });
                    if socket
                        .send(WsMessage::Text(frame.to_string().into()))
                        .await
                        .is_err()
                    {
                        debug!("ws.replay.client_disconnected");
                        return;
                    }
                }
            }
        }
    }

    loop {
        tokio::select! {
            recv_res = rx.recv() => {
                match recv_res {
                    Ok(ev) => {
                        if ev.event_type == "terminal.output" {
                            let target = ev.data.get("agent_name").and_then(|v| v.as_str()).unwrap_or("");
                            if !watched_agents.contains(target) {
                                continue;
                            }
                        }
                        let frame = json!({
                            "seq": ev.seq,
                            "event_type": ev.event_type,
                            "timestamp": ev.timestamp,
                            "data": ev.data,
                        });
                        if socket.send(WsMessage::Text(frame.to_string().into())).await.is_err() {
                            debug!("ws.send_failed_disconnect");
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                        warn!(skipped, "ws.broadcast_lagged_non_deterministic");
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                        info!("ws.broadcast_closed");
                        break;
                    }
                }
            }
            msg = socket.recv() => {
                match msg {
                    Some(Ok(WsMessage::Text(txt))) => {
                        if let Ok(ctrl) = serde_json::from_str::<Value>(&txt) {
                            match ctrl.get("type").and_then(|v| v.as_str()) {
                                Some("subscribe_terminal") => {
                                    if let Some(name) = ctrl.get("agent_name").and_then(|v| v.as_str()) {
                                        if watched_agents.insert(name.to_string()) {
                                            ctx.watch_terminal(name);
                                        }
                                        let n = name.to_string();
                                        if let Ok(Some(sess)) = ctx.db.run(move |conn| {
                                            let Some(a) = agents_repo::get_agent_by_name(conn, &n)? else {
                                                return Ok(None);
                                            };
                                            agents_repo::get_runtime_session_by_agent_id(conn, &a.id)
                                        }).await {
                                            let content = ctx.runtime.capture_pane(
                                                &sess.tmux_pane_id,
                                                ctx.config.tmux.capture_scrollback_lines as usize,
                                                true,
                                            ).await.unwrap_or_default();
                                            let snap = json!({
                                                "seq": 0,
                                                "event_type": "terminal.snapshot",
                                                "timestamp": agents_repo::now_utc(),
                                                "data": { "agent_name": name, "content": content, "runtime_state": sess.runtime_state },
                                            });
                                            let _ = socket.send(WsMessage::Text(snap.to_string().into())).await;
                                        }
                                    }
                                }
                                Some("unsubscribe_terminal") => {
                                    if let Some(name) = ctrl.get("agent_name").and_then(|v| v.as_str()) {
                                        if watched_agents.remove(name) {
                                            ctx.unwatch_terminal(name);
                                        }
                                    }
                                }
                                Some("ping") => {
                                    let pong = json!({
                                        "seq": 0,
                                        "event_type": "pong",
                                        "timestamp": agents_repo::now_utc(),
                                        "data": {},
                                    });
                                    let _ = socket.send(WsMessage::Text(pong.to_string().into())).await;
                                }
                                _ => {}
                            }
                        }
                    }
                    Some(Ok(WsMessage::Close(_))) | None => break,
                    _ => {}
                }
            }
        }
    }

    for name in watched_agents {
        ctx.unwatch_terminal(&name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn embedded_web_serves_index_spa_and_rejects_missing_assets_and_api() {
        let (mime, index_bytes) =
            embedded_web::get("index.html").expect("embedded index.html should be bundled");
        assert!(mime.starts_with("text/html"));
        let html = std::str::from_utf8(index_bytes).expect("utf-8 index.html");
        assert!(html.contains("<div id=\"root\"></div>"));

        let root_resp = serve_embedded_web(Method::GET, Uri::from_static("/")).await;
        assert_eq!(root_resp.status(), StatusCode::OK);
        assert_eq!(root_resp.headers()[header::CACHE_CONTROL], "no-cache");

        let spa_resp = serve_embedded_web(Method::GET, Uri::from_static("/tickets/42")).await;
        assert_eq!(spa_resp.status(), StatusCode::OK);

        let missing_asset =
            serve_embedded_web(Method::GET, Uri::from_static("/assets/does-not-exist.js")).await;
        assert_eq!(missing_asset.status(), StatusCode::NOT_FOUND);

        let missing_api = serve_embedded_web(Method::GET, Uri::from_static("/api/unknown")).await;
        assert_eq!(missing_api.status(), StatusCode::NOT_FOUND);
    }
}
