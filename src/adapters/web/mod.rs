//! Axum HTTP REST API, WebSocket event stream, and static SPA server.

use std::sync::Arc;

use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{Multipart, Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json};
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use serde_json::{Value, json};
use tower_http::cors::CorsLayer;
use tower_http::services::{ServeDir, ServeFile};

use crate::services::AppContext;
use crate::storage::media;
use crate::storage::repos::{agents_repo, approvals_repo, events_repo, messages_repo, tickets_repo};

pub fn build_router(ctx: Arc<AppContext>) -> Router {
    let api = Router::new()
        .route("/api/health", get(health_handler))
        .route("/api/bootstrap", get(bootstrap_handler))
        .route("/api/media", post(upload_media_handler))
        .route("/api/media/{id}", get(get_media_handler))
        .route("/api/messages", get(list_messages_handler).post(post_message_handler))
        .route("/api/agents", get(list_agents_handler))
        .route("/api/agents/{name}/terminal", get(get_terminal_snapshot_handler))
        .route("/api/agents/{name}/notify", post(notify_agent_handler))
        .route("/api/tickets", get(list_tickets_handler).post(create_ticket_handler))
        .route("/api/tickets/{id}", get(get_ticket_handler))
        .route("/api/approvals", get(list_approvals_handler))
        .route("/api/approvals/{id}/decide", post(decide_approval_handler))
        .route("/api/ws", get(ws_handler))
        .with_state(Arc::clone(&ctx))
        .layer(CorsLayer::permissive());

    let static_dir = ctx.project_root.join(&ctx.config.server.serve_static_dir);
    if static_dir.exists() {
        let index = static_dir.join("index.html");
        api.fallback_service(ServeDir::new(static_dir).not_found_service(ServeFile::new(index)))
    } else {
        api
    }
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
    let res = ctx
        .db
        .run(|conn| {
            let agents = agents_repo::list_agents(conn)?;
            let tickets = tickets_repo::list_tickets(conn, None)?;
            let messages = messages_repo::list_recent_messages(conn, None, 50)?;
            let approvals = approvals_repo::list_pending_approvals(conn)?;
            Ok(json!({
                "agents": agents,
                "tickets": tickets,
                "recent_messages": messages,
                "pending_approvals": approvals,
            }))
        })
        .await;
    match res {
        Ok(data) => (StatusCode::OK, Json(json!({ "data": data }))),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": { "code": "INTERNAL", "message": e.to_string() } })),
        ),
    }
}

async fn upload_media_handler(
    State(ctx): State<Arc<AppContext>>,
    mut multipart: Multipart,
) -> impl IntoResponse {
    while let Ok(Some(field)) = multipart.next_field().await {
        let filename = field.file_name().map(str::to_string);
        let content_type = field.content_type().map(str::to_string);
        let Ok(bytes) = field.bytes().await else {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": { "code": "INVALID_INPUT", "message": "failed reading upload bytes" } })),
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
        Json(json!({ "error": { "code": "INVALID_INPUT", "message": "missing multipart file field" } })),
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
            [("content-type", rec.mime_type.as_str())],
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

async fn list_agents_handler(State(ctx): State<Arc<AppContext>>) -> impl IntoResponse {
    match ctx.list_agents_summary().await {
        Ok(data) => (StatusCode::OK, Json(json!({ "data": data }))),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": { "code": e.code(), "message": e.to_string() } })),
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
    (
        StatusCode::OK,
        Json(json!({
            "data": {
                "snapshot": snap,
                "runtime_state": sess.runtime_state,
                "tmux_target": sess.tmux_target,
            }
        })),
    )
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
        Ok(tickets) => (StatusCode::OK, Json(json!({ "data": { "tickets": tickets } }))),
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
}

async fn create_ticket_handler(
    State(ctx): State<Arc<AppContext>>,
    Json(body): Json<CreateTicketBody>,
) -> impl IntoResponse {
    let priority = body.priority.unwrap_or_else(|| "normal".to_string());
    match ctx
        .db
        .transaction(move |conn| {
            let t = tickets_repo::create_ticket(
                conn,
                &body.title,
                &body.description,
                "[]",
                "[]",
                &priority,
                "human",
                None,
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
            Ok(t)
        })
        .await
    {
        Ok(t) => (StatusCode::OK, Json(json!({ "data": { "ticket": t } }))),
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
    match ctx.db.run(move |conn| tickets_repo::get_ticket(conn, id)).await {
        Ok(Some(t)) => (StatusCode::OK, Json(json!({ "data": { "ticket": t } }))),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": { "code": "NOT_FOUND", "message": "ticket not found" } })),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": { "code": "INTERNAL", "message": e.to_string() } })),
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
    if body.decision != "approved" && body.decision != "rejected" {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": "INVALID_INPUT", "message": "decision must be approved or rejected" } })),
        );
    }
    match ctx
        .db
        .transaction(move |conn| {
            approvals_repo::record_decision(conn, id, &body.decision, "human", body.note.as_deref())?;
            Ok(approvals_repo::get_approval_request(conn, id)?)
        })
        .await
    {
        Ok(Some(req)) => (StatusCode::OK, Json(json!({ "data": { "updated_request": req } }))),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": { "code": "NOT_FOUND", "message": "approval request not found" } })),
        ),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": "INVALID_INPUT", "message": e.to_string() } })),
        ),
    }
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
    ws.on_upgrade(move |socket| handle_ws(socket, ctx, q.after_seq))
}

async fn handle_ws(mut socket: WebSocket, ctx: Arc<AppContext>, after_seq: Option<i64>) {
    let mut rx = ctx.event_tx.subscribe();

    if let Some(seq) = after_seq {
        if let Ok(missed) = ctx
            .db
            .run(move |conn| events_repo::list_stream_events_after(conn, seq, 500))
            .await
        {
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
                    return;
                }
            }
        }
    }

    loop {
        tokio::select! {
            Ok(ev) = rx.recv() => {
                let frame = json!({
                    "seq": ev.seq,
                    "event_type": ev.event_type,
                    "timestamp": ev.timestamp,
                    "data": ev.data,
                });
                if socket.send(WsMessage::Text(frame.to_string().into())).await.is_err() {
                    break;
                }
            }
            msg = socket.recv() => {
                match msg {
                    Some(Ok(WsMessage::Close(_))) | None => break,
                    _ => {}
                }
            }
        }
    }
}
