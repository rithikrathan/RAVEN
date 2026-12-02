//! Application services and shared `AppContext`.

#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use dashmap::DashMap;
use serde_json::{Value, json};
use tokio::sync::{Notify, broadcast};
use tracing::{debug, info};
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
    pub shutdown_notify: Arc<Notify>,
    pub terminal_snapshots: DashMap<String, String>,
    pub terminal_watchers: DashMap<String, usize>,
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
            shutdown_notify: Arc::new(Notify::new()),
            terminal_snapshots: DashMap::new(),
            terminal_watchers: DashMap::new(),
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

    pub fn watch_terminal(&self, agent_name: &str) {
        self.terminal_watchers
            .entry(agent_name.to_string())
            .and_modify(|c| *c += 1)
            .or_insert(1);
    }

    pub fn unwatch_terminal(&self, agent_name: &str) {
        if let Some(mut entry) = self.terminal_watchers.get_mut(agent_name) {
            if *entry > 0 {
                *entry -= 1;
            }
        }
    }

    pub async fn daemon_status(&self) -> Result<Value, ServiceError> {
        let (agents, tickets, latest_seq) = self
            .db
            .run(|conn| {
                let agents = agents_repo::list_agents(conn)?;
                let tickets = tickets_repo::list_tickets(conn, None)?;
                let seq: i64 = conn
                    .query_row("SELECT COALESCE(MAX(seq), 0) FROM stream_events", [], |r| {
                        r.get(0)
                    })
                    .unwrap_or(0);
                Ok((agents, tickets, seq))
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
            "latest_seq": latest_seq,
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
        let cli_type = params
            .get("cli_type")
            .and_then(|v| v.as_str())
            .unwrap_or("custom")
            .to_string();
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
        let profile_name = format!("profile-{name}");

        let (agent, stream_ev) = self
            .db
            .transaction(move |conn| {
                agents_repo::upsert_agent_profile_cli(
                    conn,
                    &profile_name,
                    &role,
                    tier,
                    &cli_type,
                    requires_approval,
                )?;
                let agent = agents_repo::upsert_agent(
                    conn,
                    &new_id,
                    &name,
                    &role,
                    tier,
                    requires_approval,
                    &new_token,
                )?;
                agents_repo::set_agent_profile(conn, &agent.id, &profile_name)?;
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
                let payload = json!({
                    "agent_name": agent.name,
                    "role": agent.role,
                    "tmux_target": tmux_target_tx,
                });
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
        info!(agent = %agent.name, role = %agent.role, tier = %agent.tier.as_str(), %tmux_target, "service.register_agent.ok");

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

    pub async fn unregister_agent(&self, params: Value) -> Result<Value, ServiceError> {
        let name = params
            .get("name")
            .and_then(|v| v.as_str())
            .ok_or_else(|| DomainError::InvalidInput("missing `name`".to_string()))?
            .to_string();
        let remove = params
            .get("remove")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        let result = self
            .db
            .transaction(move |conn| {
                let Some(agent) = agents_repo::get_agent_by_name(conn, &name)? else {
                    return Ok(None);
                };
                if remove {
                    agents_repo::delete_agent_by_name(conn, &name)?;
                    Ok(Some(("removed", agent.id)))
                } else {
                    agents_repo::set_agent_availability(conn, &agent.id, "offline")?;
                    agents_repo::update_runtime_state(
                        conn,
                        &agent.id,
                        "disconnected",
                        "explicit",
                        None,
                    )?;
                    Ok(Some(("offline", agent.id)))
                }
            })
            .await?;

        let Some((status, agent_id)) = result else {
            return Err(DomainError::NotFound("agent not found".to_string()).into());
        };
        Ok(json!({ "status": status, "agent_id": agent_id }))
    }

    pub async fn list_agents_summary(&self) -> Result<Value, ServiceError> {
        let rows = self
            .db
            .run(|conn| {
                let agents = agents_repo::list_agents(conn)?;
                let mut out = Vec::with_capacity(agents.len());
                for a in agents {
                    let sess = agents_repo::get_runtime_session_by_agent_id(conn, &a.id)?;
                    let subagents = agents_repo::list_subagent_nodes(conn, &a.id)?;
                    let pending_inbox = messages_repo::count_pending_inbox_for_agent(conn, &a.id)?;
                    let active_subs = subagents.iter().filter(|s| s.status == "running").count();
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
                        "last_activity_at": sess.as_ref().map(|s| s.last_activity_at.as_str()),
                        "active_subagents": active_subs,
                        "pending_inbox": pending_inbox,
                    }));
                }
                Ok(out)
            })
            .await?;
        Ok(json!({ "agents": rows }))
    }

    pub async fn get_agent_detail(&self, name: &str) -> Result<Value, ServiceError> {
        let n = name.to_string();
        let detail = self
            .db
            .run(move |conn| {
                let Some(agent) = agents_repo::get_agent_by_name(conn, &n)? else {
                    return Ok(None);
                };
                let sess = agents_repo::get_runtime_session_by_agent_id(conn, &agent.id)?;
                let subagents = agents_repo::list_subagent_nodes(conn, &agent.id)?;
                let pending_inbox = messages_repo::count_pending_inbox_for_agent(conn, &agent.id)?;
                Ok(Some(json!({
                    "agent": {
                        "id": agent.id,
                        "name": agent.name,
                        "role": agent.role,
                        "tier": agent.tier.as_str(),
                        "requires_approval": agent.requires_approval,
                        "availability": agent.availability,
                        "current_assignment_id": agent.current_assignment_id,
                        "runtime_state": sess.as_ref().map(|s| s.runtime_state.as_str()).unwrap_or("offline"),
                        "tmux_target": sess.as_ref().map(|s| s.tmux_target.as_str()),
                        "last_activity_at": sess.as_ref().map(|s| s.last_activity_at.as_str()),
                        "pending_inbox": pending_inbox,
                    },
                    "subagents": subagents,
                    "active_assignment": agent.current_assignment_id,
                })))
            })
            .await?;
        detail.ok_or_else(|| DomainError::NotFound(format!("agent `{name}`")).into())
    }

    pub async fn inject_terminal_to_agent(
        &self,
        target_agent: &str,
        text: &str,
    ) -> Result<Value, ServiceError> {
        let target = target_agent.to_string();
        let (agent, sess, cli_opt) = self
            .db
            .run(move |conn| {
                let agent = agents_repo::get_agent_by_name(conn, &target)?;
                let sess = match agent.as_ref() {
                    Some(a) => agents_repo::get_runtime_session_by_agent_id(conn, &a.id)?,
                    None => None,
                };
                let cli = match agent.as_ref().and_then(|a| a.profile_name.as_deref()) {
                    Some(p) => agents_repo::get_profile_cli_type(conn, p)?,
                    None => None,
                };
                Ok((agent, sess, cli))
            })
            .await?;

        let agent =
            agent.ok_or_else(|| DomainError::NotFound(format!("agent `{target_agent}`")))?;
        let sess = sess.ok_or_else(|| {
            DomainError::NotFound(format!("no active session for `{target_agent}`"))
        })?;
        let cli_type = cli_opt.unwrap_or_else(|| "custom".to_string());

        let probe = self
            .runtime
            .inspect_pane_state(&sess.tmux_pane_id, &cli_type, None, false)
            .await?;
        if !probe.can_inject_direct {
            let audit_id = self
                .db
                .run({
                    let aid = agent.id.clone();
                    let t = text.to_string();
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
            .send_keys_two_step(&sess.tmux_pane_id, text)
            .await?;
        let audit_id = self
            .db
            .run({
                let aid = agent.id.clone();
                let t = text.to_string();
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
                self.inject_terminal_to_agent(&target_agent, &text).await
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

    pub async fn edit_human_message(
        &self,
        message_id: i64,
        abstract_opt: Option<String>,
        body_opt: Option<String>,
        priority_opt: Option<String>,
    ) -> Result<Value, ServiceError> {
        let res = self
            .db
            .transaction(move |conn| {
                let Some(msg) = messages_repo::edit_message(
                    conn,
                    message_id,
                    abstract_opt.as_deref(),
                    body_opt.as_deref(),
                    priority_opt.as_deref(),
                )?
                else {
                    return Ok(None);
                };

                if msg.routing_type == "mention" {
                    let mut stmt = conn.prepare(
                        "SELECT agent_id FROM message_recipients WHERE message_id = ?1 AND delivery_state = 'pending'",
                    )?;
                    let targets = stmt
                        .query_map(rusqlite::params![message_id], |r| r.get::<_, String>(0))?
                        .collect::<rusqlite::Result<Vec<String>>>()?;
                    for aid in targets {
                        let coalesce = format!("wake:{aid}");
                        events_repo::enqueue_pending_event(
                            conn,
                            "dispatch_wake",
                            Some(&coalesce),
                            &json!({ "agent_id": aid }).to_string(),
                        )?;
                    }
                }

                let ev = events_repo::append_stream_event(
                    conn,
                    "message.updated",
                    "message",
                    &msg.id.to_string(),
                    &json!({ "message": msg }).to_string(),
                )?;
                Ok(Some((msg, ev)))
            })
            .await?;

        let Some((msg, ev)) = res else {
            return Err(DomainError::NotFound("message not found".to_string()).into());
        };
        self.emit_broadcast(
            ev.seq,
            &ev.event_type,
            ev.created_at,
            serde_json::from_str(&ev.payload_json).unwrap_or(Value::Null),
        );
        self.dispatcher_wake.notify_one();
        Ok(json!({ "message": msg }))
    }

    pub async fn decide_approval(
        &self,
        request_id: i64,
        decision: &str,
        note: Option<String>,
    ) -> Result<Value, ServiceError> {
        if decision != "approved" && decision != "rejected" {
            return Err(DomainError::InvalidInput(
                "decision must be approved or rejected".to_string(),
            )
            .into());
        }
        let dec = decision.to_string();
        let (req, ev) = self
            .db
            .transaction(move |conn| {
                let Some(existing) = approvals_repo::get_approval_request(conn, request_id)? else {
                    return Ok(None);
                };
                if existing.status != "pending" {
                    return Err(rusqlite::Error::ToSqlConversionFailure(Box::new(
                        DomainError::Conflict("approval already decided".to_string()),
                    )));
                }
                approvals_repo::record_decision(conn, request_id, &dec, "human", note.as_deref())?;

                let snapshot: Value =
                    serde_json::from_str(&existing.payload_snapshot_json).unwrap_or(Value::Null);
                let now = agents_repo::now_utc();

                match existing.operation_type.as_str() {
                    "plan_execution" => {
                        let pid: i64 = existing.target_entity_id.parse().unwrap_or(0);
                        let ver = existing.target_version.unwrap_or(1);
                        let tid = snapshot.get("ticket_id").and_then(|v| v.as_i64()).unwrap_or(0);
                        if dec == "approved" {
                            conn.execute(
                                "UPDATE plan_versions SET status = 'approved' WHERE plan_id = ?1 AND version = ?2",
                                rusqlite::params![pid, ver],
                            )?;
                            conn.execute(
                                "UPDATE plans SET approved_version = ?1 WHERE id = ?2",
                                rusqlite::params![ver, pid],
                            )?;
                            if tid > 0 {
                                conn.execute(
                                    "UPDATE tickets SET status = 'ready', updated_at = ?1 WHERE id = ?2",
                                    rusqlite::params![now, tid],
                                )?;
                            }
                        } else {
                            conn.execute(
                                "UPDATE plan_versions SET status = 'rejected' WHERE plan_id = ?1 AND version = ?2",
                                rusqlite::params![pid, ver],
                            )?;
                            if tid > 0 {
                                conn.execute(
                                    "UPDATE tickets SET status = 'planning', updated_at = ?1 WHERE id = ?2",
                                    rusqlite::params![now, tid],
                                )?;
                            }
                        }
                    }
                    "heavy_agent_instruction" => {
                        let msg_id: i64 = existing.target_entity_id.parse().unwrap_or(0);
                        if dec == "approved" {
                            let targets = messages_repo::update_gated_recipients_for_message(
                                conn, msg_id, "pending",
                            )?;
                            for (aid, aname) in targets {
                                messages_repo::insert_notification_request(
                                    conn,
                                    &aid,
                                    &existing.requested_by,
                                    "mention",
                                    Some(&msg_id.to_string()),
                                    "high",
                                )?;
                                let coalesce = format!("wake:{aid}");
                                events_repo::enqueue_pending_event(
                                    conn,
                                    "dispatch_wake",
                                    Some(&coalesce),
                                    &json!({ "agent_id": aid, "agent_name": aname }).to_string(),
                                )?;
                            }
                        } else {
                            messages_repo::update_gated_recipients_for_message(
                                conn, msg_id, "rejected",
                            )?;
                        }
                    }
                    "assignment_start" => {
                        let aid: i64 = existing.target_entity_id.parse().unwrap_or(0);
                        if dec == "approved" {
                            conn.execute(
                                "UPDATE assignments SET status = 'ready', updated_at = ?1 WHERE id = ?2",
                                rusqlite::params![now, aid],
                            )?;
                            events_repo::enqueue_pending_event(
                                conn,
                                "provision_worktree",
                                None,
                                &snapshot.to_string(),
                            )?;
                        } else {
                            conn.execute(
                                "UPDATE assignments SET status = 'cancelled', updated_at = ?1 WHERE id = ?2",
                                rusqlite::params![now, aid],
                            )?;
                        }
                    }
                    "merge_integration" => {
                        let tid = snapshot.get("ticket_id").and_then(|v| v.as_i64()).unwrap_or(0);
                        if dec == "approved" && tid > 0 {
                            conn.execute(
                                "UPDATE tickets SET status = 'completed', updated_at = ?1 WHERE id = ?2",
                                rusqlite::params![now, tid],
                            )?;
                            conn.execute(
                                "UPDATE workspaces SET lifecycle_state = 'merged', updated_at = ?1 WHERE ticket_id = ?2",
                                rusqlite::params![now, tid],
                            )?;
                        }
                    }
                    _ => {}
                }

                let updated = approvals_repo::get_approval_request(conn, request_id)?;
                let ev = events_repo::append_stream_event(
                    conn,
                    "approval.decided",
                    "approval",
                    &request_id.to_string(),
                    &json!({ "request_id": request_id, "decision": dec, "updated_request": updated })
                        .to_string(),
                )?;
                Ok(updated.map(|u| (u, ev)))
            })
            .await?
            .ok_or_else(|| DomainError::NotFound("approval request not found".to_string()))?;

        self.emit_broadcast(
            ev.seq,
            &ev.event_type,
            ev.created_at,
            serde_json::from_str(&ev.payload_json).unwrap_or(Value::Null),
        );
        self.dispatcher_wake.notify_one();
        Ok(json!({ "updated_request": req }))
    }

    pub async fn get_ticket_full(&self, ticket_id: i64) -> Result<Value, ServiceError> {
        let data = self
            .db
            .run(move |conn| {
                let Some(ticket) = tickets_repo::get_ticket(conn, ticket_id)? else {
                    return Ok(None);
                };
                let history = tickets_repo::list_ticket_history(conn, ticket_id)?;
                let comments = tickets_repo::list_ticket_comments(conn, ticket_id)?;
                let investigations = tickets_repo::list_investigation_tasks(conn, ticket_id)?;
                let reports = tickets_repo::list_investigation_reports(conn, ticket_id)?;
                let plan = tickets_repo::get_plan_bundle(conn, ticket_id)?;
                let assignments = tickets_repo::list_assignments_for_ticket(conn, ticket_id)?;
                let workspaces = tickets_repo::list_workspaces_for_ticket(conn, ticket_id)?;
                let reviews = tickets_repo::list_reviews_for_ticket(conn, ticket_id)?;
                let evidence =
                    events_repo::list_evidence_events(conn, Some(ticket_id), None, None, 100)?;
                Ok(Some(json!({
                    "ticket": ticket,
                    "history": history,
                    "comments": comments,
                    "investigations": investigations,
                    "reports": reports,
                    "plan": plan,
                    "assignments": assignments,
                    "workspaces": workspaces,
                    "reviews": reviews,
                    "evidence_count": evidence.len(),
                })))
            })
            .await?;
        data.ok_or_else(|| DomainError::NotFound(format!("ticket #{ticket_id}")).into())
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
                                    conn, msg.id, &target.id, "pending",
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
        debug!(agent = %caller.name, tool, "service.mcp_call.start");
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
                let before_id = params.get("before_plain_id").and_then(|v| v.as_i64());
                let caller_id = caller.id.clone();

                let (mentions, plain, cursor) = self
                    .db
                    .transaction(move |conn| {
                        let mentions =
                            messages_repo::list_top_mentions_for_agent(conn, &caller_id)?;
                        let ids: Vec<i64> = mentions.iter().map(|m| m.id).collect();
                        messages_repo::mark_mentions_delivered(conn, &caller_id, &ids)?;

                        let cursor = messages_repo::get_cursor(conn, &caller_id)?;
                        let plain = if scope == "global" {
                            messages_repo::list_recent_messages(conn, before_id, limit)?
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
                    return Err(DomainError::InvalidInput(
                        "`message_ids` cannot be empty".to_string(),
                    )
                    .into());
                }

                let cid_check = caller.id.clone();
                let ids_check = ids.clone();
                let unauthorized = self
                    .db
                    .run(move |conn| {
                        messages_repo::verify_recipient_ownership(conn, &cid_check, &ids_check)
                    })
                    .await?;
                if !unauthorized.is_empty() {
                    return Err(DomainError::Forbidden(format!(
                        "cannot acknowledge messages not addressed to `{}`: {:?}",
                        caller.name, unauthorized
                    ))
                    .into());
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
                let out = self
                    .db
                    .transaction(move |conn| {
                        let Some(target) = agents_repo::get_agent_by_name(conn, &target_name)?
                        else {
                            return Ok(None);
                        };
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
                        Ok(Some((state, id)))
                    })
                    .await?;
                let Some((state, ev_id)) = out else {
                    return Err(DomainError::NotFound("target agent not found".to_string()).into());
                };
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
                let criteria_json =
                    serde_json::to_string(&criteria).unwrap_or_else(|_| "[]".into());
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
                self.get_ticket_full(ticket_id).await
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
                let complexity = params
                    .get("complexity")
                    .and_then(|v| v.as_str())
                    .map(str::to_string);
                let initial_statement = params
                    .get("initial_statement")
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

                let (updated, ev) = self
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
                        if complexity.is_some() || initial_statement.is_some() {
                            conn.execute(
                                "UPDATE tickets
                                 SET complexity = COALESCE(?1, complexity),
                                     initial_statement = COALESCE(?2, initial_statement),
                                     updated_at = ?3
                                 WHERE id = ?4",
                                rusqlite::params![complexity, initial_statement, now, ticket_id],
                            )?;
                        }
                        let t = tickets_repo::get_ticket(conn, ticket_id)?;
                        let ev = events_repo::append_stream_event(
                            conn,
                            "ticket.updated",
                            "ticket",
                            &ticket_id.to_string(),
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
                Ok(json!({ "ticket": updated }))
            }
            "create_investigation_task" => {
                let ticket_id = params
                    .get("ticket_id")
                    .and_then(|v| v.as_i64())
                    .ok_or_else(|| DomainError::InvalidInput("missing `ticket_id`".to_string()))?;
                let layer_num = params
                    .get("layer_num")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(1);
                let title = params
                    .get("title")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| DomainError::InvalidInput("missing `title`".to_string()))?
                    .to_string();
                let scope_prompt = params
                    .get("scope_prompt")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| DomainError::InvalidInput("missing `scope_prompt`".to_string()))?
                    .to_string();
                let depends_on = params.get("depends_on_task_id").and_then(|v| v.as_i64());
                let task_id = self
                    .db
                    .run(move |conn| {
                        tickets_repo::create_investigation_task(
                            conn,
                            ticket_id,
                            layer_num,
                            &title,
                            &scope_prompt,
                            None,
                            depends_on,
                        )
                    })
                    .await?;
                Ok(json!({ "task_id": task_id, "status": "pending" }))
            }
            "submit_layer_report" => {
                let ticket_id = params
                    .get("ticket_id")
                    .and_then(|v| v.as_i64())
                    .ok_or_else(|| DomainError::InvalidInput("missing `ticket_id`".to_string()))?;
                let task_id = params.get("task_id").and_then(|v| v.as_i64()).unwrap_or(1);
                let report = params
                    .get("report")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| DomainError::InvalidInput("missing `report`".to_string()))?
                    .to_string();
                let evidence_json = params
                    .get("evidence_refs")
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "[]".into());
                let author_id = caller.id.clone();
                let report_id = self
                    .db
                    .run(move |conn| {
                        tickets_repo::submit_investigation_report(
                            conn,
                            task_id,
                            ticket_id,
                            Some(&author_id),
                            &report,
                            &evidence_json,
                        )
                    })
                    .await?;
                Ok(json!({ "report_id": report_id, "status": "awaiting_review" }))
            }
            "submit_investigation_verdict" => {
                let ticket_id = params
                    .get("ticket_id")
                    .and_then(|v| v.as_i64())
                    .ok_or_else(|| DomainError::InvalidInput("missing `ticket_id`".to_string()))?;
                let task_id = params
                    .get("task_id")
                    .and_then(|v| v.as_i64())
                    .ok_or_else(|| DomainError::InvalidInput("missing `task_id`".to_string()))?;
                let report_id = params.get("report_id").and_then(|v| v.as_i64());
                let verdict = params
                    .get("verdict")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| DomainError::InvalidInput("missing `verdict`".to_string()))?
                    .to_string();
                let reasoning = params
                    .get("reasoning")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| DomainError::InvalidInput("missing `reasoning`".to_string()))?
                    .to_string();
                let failed = params
                    .get("failed_criteria")
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "[]".into());
                let checker_id = caller.id.clone();
                let next_status = if verdict == "needs_deeper_layer" {
                    "investigating"
                } else {
                    "planning"
                };

                self.db
                    .transaction(move |conn| {
                        tickets_repo::record_investigation_verdict(
                            conn,
                            task_id,
                            report_id,
                            Some(&checker_id),
                            &verdict,
                            &reasoning,
                            &failed,
                        )?;
                        let now = agents_repo::now_utc();
                        conn.execute(
                            "UPDATE tickets SET status = ?1, updated_at = ?2 WHERE id = ?3",
                            rusqlite::params![next_status, now, ticket_id],
                        )?;
                        Ok(())
                    })
                    .await?;
                Ok(json!({ "verdict_recorded": true, "ticket_status": next_status }))
            }
            "get_evidence" => {
                let ticket_id = params.get("ticket_id").and_then(|v| v.as_i64());
                let event_type = params
                    .get("event_type")
                    .and_then(|v| v.as_str())
                    .map(str::to_string);
                let limit = params.get("limit").and_then(|v| v.as_i64()).unwrap_or(100);
                let events = self
                    .db
                    .run(move |conn| {
                        events_repo::list_evidence_events(
                            conn,
                            ticket_id,
                            None,
                            event_type.as_deref(),
                            limit,
                        )
                    })
                    .await?;
                Ok(json!({ "events": events }))
            }
            "submit_plan" => {
                let ticket_id = params
                    .get("ticket_id")
                    .and_then(|v| v.as_i64())
                    .ok_or_else(|| DomainError::InvalidInput("missing `ticket_id`".to_string()))?;
                let markdown_body = params
                    .get("markdown_body")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| {
                        DomainError::InvalidInput("missing `markdown_body`".to_string())
                    })?
                    .to_string();
                let structured = params
                    .get("structured_plan")
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "{}".into());
                let author = caller.name.clone();
                let (plan_id, version, ev) = self
                    .db
                    .transaction(move |conn| {
                        let (pid, ver) = tickets_repo::save_plan_draft(
                            conn,
                            ticket_id,
                            &author,
                            &markdown_body,
                            &structured,
                        )?;
                        let now = agents_repo::now_utc();
                        conn.execute(
                            "UPDATE plan_versions SET status = 'submitted' WHERE plan_id = ?1 AND version = ?2",
                            rusqlite::params![pid, ver],
                        )?;
                        conn.execute(
                            "UPDATE tickets SET status = 'awaiting_plan_approval', updated_at = ?1 WHERE id = ?2",
                            rusqlite::params![now, ticket_id],
                        )?;
                        approvals_repo::create_approval_request(
                            conn,
                            "plan_execution",
                            "plan_version",
                            &pid.to_string(),
                            Some(ver),
                            &author,
                            &format!("Approve plan v{ver} for ticket #{ticket_id}"),
                            &json!({ "ticket_id": ticket_id, "plan_id": pid, "version": ver })
                                .to_string(),
                        )?;
                        let ev = events_repo::append_stream_event(
                            conn,
                            "approval.requested",
                            "plan_version",
                            &pid.to_string(),
                            &json!({ "ticket_id": ticket_id, "version": ver }).to_string(),
                        )?;
                        Ok((pid, ver, ev))
                    })
                    .await?;
                self.emit_broadcast(
                    ev.seq,
                    &ev.event_type,
                    ev.created_at,
                    serde_json::from_str(&ev.payload_json).unwrap_or(Value::Null),
                );
                Ok(
                    json!({ "plan_id": plan_id, "version": version, "status": "awaiting_plan_approval" }),
                )
            }
            "assign_worker" => {
                let ticket_id = params
                    .get("ticket_id")
                    .and_then(|v| v.as_i64())
                    .ok_or_else(|| DomainError::InvalidInput("missing `ticket_id`".to_string()))?;
                let agent_name = params
                    .get("agent_name")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| DomainError::InvalidInput("missing `agent_name`".to_string()))?
                    .to_string();
                let subtask_title = params
                    .get("subtask_title")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| {
                        DomainError::InvalidInput("missing `subtask_title`".to_string())
                    })?
                    .to_string();
                let prompt = params
                    .get("prompt")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| DomainError::InvalidInput("missing `prompt`".to_string()))?
                    .to_string();
                let deps: Vec<i64> = params
                    .get("depends_on_assignment_ids")
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|v| v.as_i64()).collect())
                    .unwrap_or_default();
                let provision = params
                    .get("provision_worktree")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                let caller_name = caller.name.clone();
                let heavy_gates = self.config.security.heavy_roles_require_approval;

                let (assignment_id, status) = self
                    .db
                    .transaction(move |conn| {
                        let Some(target) = agents_repo::get_agent_by_name(conn, &agent_name)?
                        else {
                            return Ok(None);
                        };
                        let aid = tickets_repo::create_assignment(
                            conn,
                            ticket_id,
                            &target.id,
                            &subtask_title,
                            &prompt,
                            "pending",
                        )?;
                        for dep in &deps {
                            tickets_repo::add_assignment_dependency(conn, aid, *dep)?;
                        }
                        let deps_done = tickets_repo::are_assignment_deps_completed(conn, aid)?;
                        let next_status = if !deps_done {
                            "blocked_by_dep"
                        } else if target.requires_approval && heavy_gates {
                            approvals_repo::create_approval_request(
                                conn,
                                "assignment_start",
                                "assignment",
                                &aid.to_string(),
                                None,
                                &caller_name,
                                &format!(
                                    "Approve assignment `{subtask_title}` for @{}",
                                    target.name
                                ),
                                &json!({
                                    "ticket_id": ticket_id,
                                    "assignment_id": aid,
                                    "agent_id": target.id,
                                })
                                .to_string(),
                            )?;
                            "awaiting_approval"
                        } else {
                            if provision {
                                events_repo::enqueue_pending_event(
                                    conn,
                                    "provision_worktree",
                                    None,
                                    &json!({
                                        "ticket_id": ticket_id,
                                        "assignment_id": aid,
                                        "agent_id": target.id,
                                    })
                                    .to_string(),
                                )?;
                            }
                            "ready"
                        };
                        conn.execute(
                            "UPDATE assignments SET status = ?1 WHERE id = ?2",
                            rusqlite::params![next_status, aid],
                        )?;
                        Ok(Some((aid, next_status.to_string())))
                    })
                    .await?
                    .ok_or_else(|| DomainError::NotFound("target agent not found".to_string()))?;
                self.dispatcher_wake.notify_one();
                Ok(json!({ "assignment_id": assignment_id, "status": status }))
            }
            "submit_assignment_result" => {
                let assignment_id = params
                    .get("assignment_id")
                    .and_then(|v| v.as_i64())
                    .ok_or_else(|| {
                        DomainError::InvalidInput("missing `assignment_id`".to_string())
                    })?;
                let status = params
                    .get("status")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| DomainError::InvalidInput("missing `status`".to_string()))?
                    .to_string();
                let summary = params
                    .get("summary")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| DomainError::InvalidInput("missing `summary`".to_string()))?
                    .to_string();
                let tests = params
                    .get("test_results")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                let caller_id = caller.id.clone();

                let next_assignment_status = if status == "succeeded" {
                    "review"
                } else {
                    "failed"
                };
                self.db
                    .transaction(move |conn| {
                        let ticket_id: i64 = conn.query_row(
                            "SELECT ticket_id FROM assignments WHERE id = ?1",
                            rusqlite::params![assignment_id],
                            |r| r.get(0),
                        )?;
                        let run_id = tickets_repo::complete_latest_execution_run(
                            conn,
                            assignment_id,
                            &caller_id,
                            &status,
                            &summary,
                        )?;
                        for tr in &tests {
                            let cmd = tr.get("command").and_then(|v| v.as_str()).unwrap_or("");
                            let code = tr.get("exit_code").and_then(|v| v.as_i64()).unwrap_or(1);
                            let passed = tr.get("passed").and_then(|v| v.as_bool()).unwrap_or(code == 0);
                            let out = tr
                                .get("output_excerpt")
                                .and_then(|v| v.as_str())
                                .unwrap_or("");
                            tickets_repo::insert_test_result(
                                conn,
                                ticket_id,
                                Some(assignment_id),
                                run_id,
                                cmd,
                                code,
                                passed,
                                out,
                            )?;
                        }
                        let now = agents_repo::now_utc();
                        conn.execute(
                            "UPDATE assignments SET status = ?1, updated_at = ?2 WHERE id = ?3",
                            rusqlite::params![next_assignment_status, now, assignment_id],
                        )?;
                        if status == "succeeded" {
                            conn.execute(
                                "UPDATE workspaces SET lifecycle_state = 'awaiting_review', updated_at = ?1 WHERE assignment_id = ?2",
                                rusqlite::params![now, assignment_id],
                            )?;
                        }
                        Ok(())
                    })
                    .await?;
                Ok(json!({ "assignment_id": assignment_id, "status": next_assignment_status }))
            }
            "submit_review" => {
                let ticket_id = params
                    .get("ticket_id")
                    .and_then(|v| v.as_i64())
                    .ok_or_else(|| DomainError::InvalidInput("missing `ticket_id`".to_string()))?;
                let assignment_id = params.get("assignment_id").and_then(|v| v.as_i64());
                let decision = params
                    .get("decision")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| DomainError::InvalidInput("missing `decision`".to_string()))?
                    .to_string();
                let reasoning = params
                    .get("reasoning")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| DomainError::InvalidInput("missing `reasoning`".to_string()))?
                    .to_string();
                let reviewer = caller.name.clone();
                let review_id = self
                    .db
                    .transaction(move |conn| {
                        let rid = tickets_repo::record_review(
                            conn,
                            ticket_id,
                            assignment_id,
                            &reviewer,
                            &decision,
                            &reasoning,
                            "[]",
                            "[]",
                        )?;
                        if decision == "approved"
                            && let Some(aid) = assignment_id
                        {
                            let now = agents_repo::now_utc();
                            conn.execute(
                                "UPDATE assignments SET status = 'completed', updated_at = ?1 WHERE id = ?2",
                                rusqlite::params![now, aid],
                            )?;
                        }
                        Ok(rid)
                    })
                    .await?;
                Ok(json!({ "review_id": review_id }))
            }
            _ => Err(DomainError::InvalidInput(format!("unknown MCP tool `{tool}`")).into()),
        }
    }
}
