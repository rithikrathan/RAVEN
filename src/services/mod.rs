//! Application services and shared `AppContext`.

#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use dashmap::DashMap;
use serde_json::{Value, json};
use tokio::sync::{Notify, broadcast};
use uuid::Uuid;

use crate::adapters::git::GitWorktreeAdapter;
use crate::adapters::runtime::RuntimeAdapter;
use crate::config::RavenConfig;
use crate::domain::DomainError;
use crate::domain::agents::{Agent, AgentTier, is_valid_agent_name};
use crate::domain::messaging::{
    ParsedComposerInput, Priority, RoutingType, derive_abstract, normalize_mcp_receivers,
    parse_composer_input,
};
use crate::domain::ticketing::{AcceptanceCriterion, TicketStatus, validate_ticket_transition};
use crate::storage::repos::{
    agents_repo, approvals_repo, events_repo, messages_repo, tickets_repo,
};
use crate::storage::{DbHandle, StorageError};

#[derive(Debug, Clone)]
pub struct BroadcastEvent {
    pub seq: i64,
    pub event_type: String,
    pub timestamp: String,
    pub data: Value,
}

#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    #[error("{0}")]
    Domain(#[from] DomainError),

    #[error("storage error: {0}")]
    Storage(#[from] StorageError),

    #[error("runtime error: {0}")]
    Runtime(#[from] crate::adapters::runtime::RuntimeError),

    #[error("git error: {0}")]
    Git(#[from] crate::adapters::git::GitError),

    #[error("agent busy: {0}")]
    AgentBusy(String),

    #[error("internal error: {0}")]
    Internal(String),
}

impl ServiceError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Domain(DomainError::InvalidInput(_)) => "INVALID_INPUT",
            Self::Domain(DomainError::InvalidTransition { .. }) => "INVALID_TRANSITION",
            Self::Domain(DomainError::Forbidden(_)) => "FORBIDDEN",
            Self::Domain(DomainError::NotFound(_)) => "NOT_FOUND",
            Self::Domain(DomainError::Conflict(_)) => "CONFLICT",
            Self::AgentBusy(_) => "AGENT_BUSY",
            Self::Storage(_) | Self::Runtime(_) | Self::Git(_) | Self::Internal(_) => "INTERNAL",
        }
    }
}

pub struct AppContext {
    pub project_root: PathBuf,
    pub raven_dir: PathBuf,
    pub config: RavenConfig,
    pub db: DbHandle,
    pub runtime: Arc<dyn RuntimeAdapter>,
    pub git: GitWorktreeAdapter,
    pub event_tx: broadcast::Sender<BroadcastEvent>,
    pub dispatcher_wake: Arc<Notify>,
    pub terminal_snapshots: DashMap<String, String>,
    pub started_at: Instant,
}

impl AppContext {
    pub fn new(
        project_root: PathBuf,
        raven_dir: PathBuf,
        config: RavenConfig,
        db: DbHandle,
        runtime: Arc<dyn RuntimeAdapter>,
    ) -> Self {
        let (event_tx, _) = broadcast::channel(512);
        Self {
            git: GitWorktreeAdapter::new(&project_root),
            project_root,
            raven_dir,
            config,
            db,
            runtime,
            event_tx,
            dispatcher_wake: Arc::new(Notify::new()),
            terminal_snapshots: DashMap::new(),
            started_at: Instant::now(),
        }
    }

    pub fn emit_broadcast(&self, seq: i64, event_type: &str, timestamp: String, data: Value) {
        let _ = self.event_tx.send(BroadcastEvent {
            seq,
            event_type: event_type.to_string(),
            timestamp,
            data,
        });
    }

    pub async fn daemon_status(&self) -> Result<Value, ServiceError> {
        let (agents, tickets) = self
            .db
            .run(|conn| {
                let agents = agents_repo::list_agents(conn)?;
                let tickets = tickets_repo::list_tickets(conn, None)?;
                Ok((agents, tickets))
            })
            .await?;

        Ok(json!({
            "status": "online",
            "project_name": self.config.project.name,
            "project_root": self.project_root.display().to_string(),
            "pid": std::process::id(),
            "uptime_secs": self.started_at.elapsed().as_secs(),
            "agent_count": agents.len(),
            "ticket_count": tickets.len(),
        }))
    }

    pub async fn register_agent(&self, params: Value) -> Result<Value, ServiceError> {
        let name = params
            .get("name")
            .and_then(|v| v.as_str())
            .ok_or_else(|| DomainError::InvalidInput("missing `name`".to_string()))?
            .to_string();
        if !is_valid_agent_name(&name) {
            return Err(DomainError::InvalidInput(format!("invalid agent name `{name}`")).into());
        }
        let role = params
            .get("role")
            .and_then(|v| v.as_str())
            .unwrap_or("coder")
            .to_string();
        let tier_str = params
            .get("tier")
            .and_then(|v| v.as_str())
            .unwrap_or("light");
        let tier = AgentTier::parse(tier_str)
            .ok_or_else(|| DomainError::InvalidInput(format!("invalid tier `{tier_str}`")))?;
        let requires_approval = params
            .get("requires_approval")
            .and_then(|v| v.as_bool())
            .unwrap_or(tier == AgentTier::Heavy);
        let pane_id = params
            .get("pane_id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| DomainError::InvalidInput("missing `pane_id`".to_string()))?
            .to_string();

        let pane = self.runtime.resolve_pane_by_id(&pane_id).await?;
        let tmux_target = pane.target();
        let tmux_target_tx = tmux_target.clone();
        let new_id = Uuid::new_v4().to_string();
        let new_token = Uuid::new_v4().to_string();
        let sess_id = Uuid::new_v4().to_string();

        let (agent, stream_ev) = self
            .db
            .transaction(move |conn| {
                let agent = agents_repo::upsert_agent(
                    conn,
                    &new_id,
                    &name,
                    &role,
                    tier,
                    requires_approval,
                    &new_token,
                )?;
                agents_repo::upsert_runtime_session(
                    conn,
                    &sess_id,
                    &agent.id,
                    &pane.session_name,
                    &pane.window_index,
                    &pane.pane_index,
                    &pane.pane_id,
                    &tmux_target_tx,
                    pane.pane_pid,
                    Some(&pane.current_command),
                    "idle",
                    "probe",
                )?;
                let payload = json!({ "agent_name": agent.name, "role": agent.role, "tmux_target": tmux_target_tx });
                let ev = events_repo::append_stream_event(
                    conn,
                    "agent.registered",
                    "agent",
                    &agent.id,
                    &payload.to_string(),
                )?;
                Ok((agent, ev))
            })
            .await?;

        self.emit_broadcast(
            stream_ev.seq,
            &stream_ev.event_type,
            stream_ev.created_at,
            serde_json::from_str(&stream_ev.payload_json).unwrap_or(Value::Null),
        );

        Ok(json!({
            "agent_id": agent.id,
            "name": agent.name,
            "role": agent.role,
            "tier": agent.tier.as_str(),
            "requires_approval": agent.requires_approval,
            "auth_token": agent.auth_token,
            "tmux_target": tmux_target,
        }))
    }

    pub async fn list_agents_summary(&self) -> Result<Value, ServiceError> {
        let rows = self
            .db
            .run(|conn| {
                let agents = agents_repo::list_agents(conn)?;
                let mut out = Vec::with_capacity(agents.len());
                for a in agents {
                    let sess = agents_repo::get_runtime_session_by_agent_id(conn, &a.id)?;
                    out.push(json!({
                        "id": a.id,
                        "name": a.name,
                        "role": a.role,
                        "tier": a.tier.as_str(),
                        "requires_approval": a.requires_approval,
                        "availability": a.availability,
                        "current_assignment_id": a.current_assignment_id,
                        "runtime_state": sess.as_ref().map(|s| s.runtime_state.as_str()).unwrap_or("offline"),
                        "tmux_target": sess.as_ref().map(|s| s.tmux_target.as_str()),
                    }));
                }
                Ok(out)
            })
            .await?;
        Ok(json!({ "agents": rows }))
    }

    pub async fn send_human_composer(
        &self,
        raw_text: &str,
        abstract_opt: Option<&str>,
        ticket_id: Option<i64>,
        reply_to_id: Option<i64>,
        attachments: Vec<String>,
        priority_str: Option<&str>,
    ) -> Result<Value, ServiceError> {
        let priority = priority_str
            .and_then(Priority::parse)
            .unwrap_or(Priority::Normal);

        let agents = self.db.run(|conn| agents_repo::list_agents(conn)).await?;
        let parsed = parse_composer_input(raw_text, !attachments.is_empty(), |h| {
            agents.iter().any(|a| a.name == h)
        })?;

        match parsed {
            ParsedComposerInput::Inject { target_agent, text } => {
                let (agent, sess) = self
                    .db
                    .run({
                        let target = target_agent.clone();
                        move |conn| {
                            let agent = agents_repo::get_agent_by_name(conn, &target)?;
                            let sess = match agent.as_ref() {
                                Some(a) => agents_repo::get_runtime_session_by_agent_id(conn, &a.id)?,
                                None => None,
                            };
                            Ok((agent, sess))
                        }
                    })
                    .await?;
                let agent = agent
                    .ok_or_else(|| DomainError::NotFound(format!("agent `{target_agent}`")))?;
                let sess = sess.ok_or_else(|| {
                    DomainError::NotFound(format!("no active session for `{target_agent}`"))
                })?;

                let probe = self
                    .runtime
                    .inspect_pane_state(&sess.tmux_pane_id, "custom", None, false)
                    .await?;
                if !probe.can_inject_direct {
                    let audit_id = self
                        .db
                        .run({
                            let aid = agent.id.clone();
                            let t = text.clone();
                            let tgt = sess.tmux_target.clone();
                            move |conn| {
                                messages_repo::insert_terminal_injection_audit(
                                    conn,
                                    &aid,
                                    "human",
                                    &t,
                                    &tgt,
                                    false,
                                    Some("pane busy or unsafe"),
                                )
                            }
                        })
                        .await?;
                    return Ok(json!({
                        "kind": "terminal_injection",
                        "delivered": false,
                        "audit_id": audit_id,
                        "reason": "pane busy or unsafe",
                    }));
                }

                self.runtime
                    .send_keys_two_step(&sess.tmux_pane_id, &text)
                    .await?;
                let audit_id = self
                    .db
                    .run({
                        let aid = agent.id.clone();
                        let t = text.clone();
                        let tgt = sess.tmux_target.clone();
                        move |conn| {
                            messages_repo::insert_terminal_injection_audit(
                                conn, &aid, "human", &t, &tgt, true, None,
                            )
                        }
                    })
                    .await?;
                Ok(json!({
                    "kind": "terminal_injection",
                    "delivered": true,
                    "audit_id": audit_id,
                }))
            }
            ParsedComposerInput::Message {
                routing_type,
                receivers,
                body,
            } => {
                let abs = abstract_opt
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| derive_abstract(&body));
                let (msg, ev) = self
                    .persist_message(
                        routing_type,
                        "human",
                        "human",
                        &abs,
                        &body,
                        &receivers,
                        &attachments,
                        priority,
                        reply_to_id,
                        ticket_id,
                    )
                    .await?;
                self.emit_broadcast(
                    ev.seq,
                    &ev.event_type,
                    ev.created_at,
                    serde_json::from_str(&ev.payload_json).unwrap_or(Value::Null),
                );
                self.dispatcher_wake.notify_one();
                Ok(json!({ "kind": "message", "message": msg }))
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn persist_message(
        &self,
        routing_type: RoutingType,
        sender_type: &str,
        sender_name: &str,
        abstract_text: &str,
        body: &str,
        receivers: &[String],
        attachments: &[String],
        priority: Priority,
        reply_to_id: Option<i64>,
        ticket_id: Option<i64>,
    ) -> Result<(messages_repo::MessageRecord, events_repo::StreamEvent), ServiceError> {
        let rt_str = routing_type.as_str().to_string();
        let st = sender_type.to_string();
        let sn = sender_name.to_string();
        let abs = abstract_text.to_string();
        let bd = body.to_string();
        let recs = receivers.to_vec();
        let atts = attachments.to_vec();
        let prio = priority.as_str().to_string();
        let heavy_gates = self.config.security.heavy_roles_require_approval;

        self.db
            .transaction(move |conn| {
                let msg = messages_repo::insert_message(
                    conn,
                    &rt_str,
                    &st,
                    &sn,
                    &abs,
                    &bd,
                    &prio,
                    reply_to_id,
                    ticket_id,
                )?;
                for att in &atts {
                    messages_repo::link_message_attachment(conn, msg.id, att)?;
                }

                if rt_str == "mention" {
                    for handle in &recs {
                        if let Some(target) = agents_repo::get_agent_by_name(conn, handle)? {
                            if target.requires_approval && st == "agent" && heavy_gates {
                                messages_repo::insert_recipient(
                                    conn,
                                    msg.id,
                                    &target.id,
                                    "gated_approval",
                                )?;
                                approvals_repo::create_approval_request(
                                    conn,
                                    "heavy_agent_instruction",
                                    "message",
                                    &msg.id.to_string(),
                                    None,
                                    &sn,
                                    &format!(
                                        "Allow @{sn} to instruct heavy agent @{}",
                                        target.name
                                    ),
                                    &json!({ "message_id": msg.id, "target": target.name })
                                        .to_string(),
                                )?;
                            } else {
                                messages_repo::insert_recipient(
                                    conn,
                                    msg.id,
                                    &target.id,
                                    "pending",
                                )?;
                                messages_repo::insert_notification_request(
                                    conn,
                                    &target.id,
                                    &sn,
                                    "mention",
                                    Some(&msg.id.to_string()),
                                    &prio,
                                )?;
                                let coalesce = format!("wake:{}", target.id);
                                events_repo::enqueue_pending_event(
                                    conn,
                                    "dispatch_wake",
                                    Some(&coalesce),
                                    &json!({ "agent_id": target.id, "agent_name": target.name })
                                        .to_string(),
                                )?;
                            }
                        }
                    }
                }

                let payload = json!({ "message": msg, "receivers": recs, "attachments": atts });
                let ev = events_repo::append_stream_event(
                    conn,
                    "message.created",
                    "message",
                    &msg.id.to_string(),
                    &payload.to_string(),
                )?;
                Ok((msg, ev))
            })
            .await
            .map_err(Into::into)
    }

    pub async fn handle_mcp_call(
        &self,
        caller: &Agent,
        method: &str,
        params: Value,
    ) -> Result<Value, ServiceError> {
        let tool = method.strip_prefix("mcp.").unwrap_or(method);
        match tool {
            "read_messages" => {
                let scope = params
                    .get("scope")
                    .and_then(|v| v.as_str())
                    .unwrap_or("inbox")
                    .to_string();
                let limit = params
                    .get("limit")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(50)
                    .clamp(1, 200);
                let caller_id = caller.id.clone();

                let (mentions, plain, cursor) = self
                    .db
                    .transaction(move |conn| {
                        let mentions = messages_repo::list_top_mentions_for_agent(conn, &caller_id)?;
                        let ids: Vec<i64> = mentions.iter().map(|m| m.id).collect();
                        messages_repo::mark_mentions_delivered(conn, &caller_id, &ids)?;

                        let cursor = messages_repo::get_cursor(conn, &caller_id)?;
                        let plain = if scope == "global" {
                            messages_repo::list_recent_messages(conn, None, limit)?
                        } else {
                            let rows = messages_repo::list_plain_after(conn, cursor, limit)?;
                            if let Some(max_id) = rows.iter().map(|r| r.id).max() {
                                messages_repo::advance_cursor(conn, &caller_id, max_id)?;
                            }
                            rows
                        };
                        let new_cursor = messages_repo::get_cursor(conn, &caller_id)?;
                        Ok((mentions, plain, new_cursor))
                    })
                    .await?;

                Ok(json!({
                    "top_mentions": mentions,
                    "global_plain": plain,
                    "cursor": {
                        "last_seen_plain_id": cursor,
                        "has_more_plain": plain.len() as i64 >= limit
                    }
                }))
            }
            "send_message" => {
                let abs = params
                    .get("abstract")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| DomainError::InvalidInput("missing `abstract`".to_string()))?;
                let body = params
                    .get("body")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| DomainError::InvalidInput("missing `body`".to_string()))?;
                let raw_recs: Vec<String> = params
                    .get("receivers")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|x| x.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_else(|| vec!["*".to_string()]);
                let attachments: Vec<String> = params
                    .get("attachments")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|x| x.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                let priority = params
                    .get("priority")
                    .and_then(|v| v.as_str())
                    .and_then(Priority::parse)
                    .unwrap_or(Priority::Normal);
                let reply_to = params.get("reply_to").and_then(|v| v.as_i64());
                let ticket_id = params.get("ticket_id").and_then(|v| v.as_i64());

                let agents = self.db.run(|conn| agents_repo::list_agents(conn)).await?;
                let (routing_type, recs) =
                    normalize_mcp_receivers(&raw_recs, |h| agents.iter().any(|a| a.name == h))?;

                let (msg, ev) = self
                    .persist_message(
                        routing_type,
                        "agent",
                        &caller.name,
                        abs,
                        body,
                        &recs,
                        &attachments,
                        priority,
                        reply_to,
                        ticket_id,
                    )
                    .await?;
                self.emit_broadcast(
                    ev.seq,
                    &ev.event_type,
                    ev.created_at,
                    serde_json::from_str(&ev.payload_json).unwrap_or(Value::Null),
                );
                self.dispatcher_wake.notify_one();
                Ok(json!({
                    "message_id": msg.id,
                    "routing_type": msg.routing_type,
                    "status": msg.status,
                }))
            }
            "ack_message" => {
                let ids: Vec<i64> = params
                    .get("message_ids")
                    .and_then(|v| v.as_array())
                    .ok_or_else(|| DomainError::InvalidInput("missing `message_ids`".to_string()))?
                    .iter()
                    .filter_map(|v| v.as_i64())
                    .collect();
                if ids.is_empty() {
                    return Err(DomainError::InvalidInput("`message_ids` cannot be empty".to_string()).into());
                }
                let caller_id = caller.id.clone();
                let caller_name = caller.name.clone();
                let (acked, ev) = self
                    .db
                    .transaction(move |conn| {
                        let count = messages_repo::ack_mentions(conn, &caller_id, &ids)?;
                        let payload = json!({ "message_ids": ids, "agent_name": caller_name, "count": count });
                        let ev = events_repo::append_stream_event(
                            conn,
                            "message.acked",
                            "message",
                            "batch",
                            &payload.to_string(),
                        )?;
                        Ok((ids, ev))
                    })
                    .await?;
                self.emit_broadcast(
                    ev.seq,
                    &ev.event_type,
                    ev.created_at,
                    serde_json::from_str(&ev.payload_json).unwrap_or(Value::Null),
                );
                Ok(json!({ "acked_ids": acked, "acked_at": agents_repo::now_utc() }))
            }
            "notify" => {
                let target_name = params
                    .get("agent_name")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| DomainError::InvalidInput("missing `agent_name`".to_string()))?
                    .to_string();
                let caller_name = caller.name.clone();
                let (state, ev_id) = self
                    .db
                    .transaction(move |conn| {
                        let target = agents_repo::get_agent_by_name(conn, &target_name)?
                            .ok_or_else(|| {
                                StorageError::Sqlite(rusqlite::Error::QueryReturnedNoRows)
                            })?;
                        let sess = agents_repo::get_runtime_session_by_agent_id(conn, &target.id)?;
                        let state = sess
                            .map(|s| s.runtime_state)
                            .unwrap_or_else(|| "offline".to_string());
                        messages_repo::insert_notification_request(
                            conn,
                            &target.id,
                            &caller_name,
                            "explicit_notify",
                            None,
                            "normal",
                        )?;
                        let coalesce = format!("wake:{}", target.id);
                        let id = events_repo::enqueue_pending_event(
                            conn,
                            "dispatch_wake",
                            Some(&coalesce),
                            &json!({ "agent_id": target.id, "agent_name": target.name })
                                .to_string(),
                        )?;
                        Ok((state, id))
                    })
                    .await?;
                self.dispatcher_wake.notify_one();
                Ok(json!({ "queued": true, "event_id": ev_id, "current_runtime_state": state }))
            }
            "list_agents" => self.list_agents_summary().await,
            "get_attachment" => {
                let att_id = params
                    .get("attachment_id")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| {
                        DomainError::InvalidInput("missing `attachment_id`".to_string())
                    })?
                    .to_string();
                let rec = self
                    .db
                    .run(move |conn| messages_repo::get_attachment(conn, &att_id))
                    .await?
                    .ok_or_else(|| DomainError::NotFound("attachment not found".to_string()))?;
                let abs = crate::storage::media::resolve_media_path(
                    &self.raven_dir,
                    &rec.storage_rel_path,
                );
                Ok(json!({
                    "attachment_id": rec.id,
                    "abs_path": abs.display().to_string(),
                    "rel_path": rec.storage_rel_path,
                    "original_filename": rec.original_filename,
                    "mime_type": rec.mime_type,
                    "size_bytes": rec.size_bytes,
                }))
            }
            "create_ticket" => {
                let title = params
                    .get("title")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| DomainError::InvalidInput("missing `title`".to_string()))?
                    .to_string();
                let description = params
                    .get("description")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| DomainError::InvalidInput("missing `description`".to_string()))?
                    .to_string();
                let priority = params
                    .get("priority")
                    .and_then(|v| v.as_str())
                    .unwrap_or("normal")
                    .to_string();
                let criteria: Vec<AcceptanceCriterion> = params
                    .get("acceptance_criteria")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|x| x.as_str())
                            .map(|text| AcceptanceCriterion {
                                id: Uuid::new_v4().to_string(),
                                text: text.to_string(),
                                done: false,
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let criteria_json = serde_json::to_string(&criteria).unwrap_or_else(|_| "[]".into());
                let labels_json = params
                    .get("labels")
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "[]".into());
                let created_by = caller.name.clone();

                let (ticket, ev) = self
                    .db
                    .transaction(move |conn| {
                        let t = tickets_repo::create_ticket(
                            conn,
                            &title,
                            &description,
                            &criteria_json,
                            &labels_json,
                            &priority,
                            &created_by,
                            None,
                        )?;
                        tickets_repo::append_ticket_history(
                            conn,
                            t.id,
                            &created_by,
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
                    .await?;
                self.emit_broadcast(
                    ev.seq,
                    &ev.event_type,
                    ev.created_at,
                    serde_json::from_str(&ev.payload_json).unwrap_or(Value::Null),
                );
                Ok(json!({ "ticket_id": ticket.id, "status": ticket.status }))
            }
            "get_ticket" => {
                let ticket_id = params
                    .get("ticket_id")
                    .and_then(|v| v.as_i64())
                    .ok_or_else(|| DomainError::InvalidInput("missing `ticket_id`".to_string()))?;
                let ticket = self
                    .db
                    .run(move |conn| tickets_repo::get_ticket(conn, ticket_id))
                    .await?
                    .ok_or_else(|| DomainError::NotFound(format!("ticket #{ticket_id}")))?;
                Ok(json!({ "ticket": ticket }))
            }
            "list_tickets" => {
                let status = params
                    .get("status")
                    .and_then(|v| v.as_str())
                    .map(str::to_string);
                let tickets = self
                    .db
                    .run(move |conn| tickets_repo::list_tickets(conn, status.as_deref()))
                    .await?;
                Ok(json!({ "tickets": tickets }))
            }
            "update_ticket" => {
                let ticket_id = params
                    .get("ticket_id")
                    .and_then(|v| v.as_i64())
                    .ok_or_else(|| DomainError::InvalidInput("missing `ticket_id`".to_string()))?;
                let next_status = params
                    .get("status")
                    .and_then(|v| v.as_str())
                    .map(str::to_string);
                let actor_role = caller.role.clone();
                let actor_name = caller.name.clone();

                let ticket = self
                    .db
                    .run(move |conn| tickets_repo::get_ticket(conn, ticket_id))
                    .await?
                    .ok_or_else(|| DomainError::NotFound(format!("ticket #{ticket_id}")))?;

                if let Some(ref ns) = next_status {
                    let from = TicketStatus::parse(&ticket.status).ok_or_else(|| {
                        ServiceError::Internal(format!("corrupt ticket status `{}`", ticket.status))
                    })?;
                    let to = TicketStatus::parse(ns).ok_or_else(|| {
                        DomainError::InvalidInput(format!("unknown ticket status `{ns}`"))
                    })?;
                    validate_ticket_transition(from, to, &actor_role)?;
                }

                let updated = self
                    .db
                    .transaction(move |conn| {
                        let now = agents_repo::now_utc();
                        if let Some(ref ns) = next_status {
                            conn.execute(
                                "UPDATE tickets SET status = ?1, updated_at = ?2 WHERE id = ?3",
                                rusqlite::params![ns, now, ticket_id],
                            )?;
                            tickets_repo::append_ticket_history(
                                conn,
                                ticket_id,
                                &actor_name,
                                "status_changed",
                                Some(&ticket.status),
                                Some(ns),
                                "{}",
                            )?;
                        }
                        Ok(tickets_repo::get_ticket(conn, ticket_id)?)
                    })
                    .await?
                    .ok_or_else(|| DomainError::NotFound(format!("ticket #{ticket_id}")))?;

                Ok(json!({ "ticket": updated }))
            }
            _ => Err(DomainError::InvalidInput(format!("unknown MCP tool `{tool}`")).into()),
        }
    }
}
