//! Agent, runtime session, and subagent repository functions.

use chrono::{SecondsFormat, Utc};
use rusqlite::{Connection, OptionalExtension, params};

use crate::domain::agents::{Agent, AgentTier, RuntimeSession};
use crate::storage::StorageError;

pub fn now_utc() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

pub fn upsert_project_meta(conn: &Connection, key: &str, value: &str) -> Result<(), StorageError> {
    let now = now_utc();
    conn.execute(
        "INSERT INTO project_meta (key, value, updated_at)
         VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
        params![key, value, now],
    )?;
    Ok(())
}

pub fn get_agent_by_name(conn: &Connection, name: &str) -> Result<Option<Agent>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT id, name, profile_name, role, tier, requires_approval, availability,
                current_assignment_id, auth_token, last_seen_at, created_at, updated_at
         FROM agents WHERE name = ?1",
    )?;
    let row = stmt
        .query_row(params![name], |row| {
            let tier_str: String = row.get(4)?;
            Ok(Agent {
                id: row.get(0)?,
                name: row.get(1)?,
                profile_name: row.get(2)?,
                role: row.get(3)?,
                tier: AgentTier::parse(&tier_str).unwrap_or(AgentTier::Light),
                requires_approval: row.get::<_, i64>(5)? != 0,
                availability: row.get(6)?,
                current_assignment_id: row.get(7)?,
                auth_token: row.get(8)?,
                last_seen_at: row.get(9)?,
                created_at: row.get(10)?,
                updated_at: row.get(11)?,
            })
        })
        .optional()?;
    Ok(row)
}

pub fn list_agents(conn: &Connection) -> Result<Vec<Agent>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT id, name, profile_name, role, tier, requires_approval, availability,
                current_assignment_id, auth_token, last_seen_at, created_at, updated_at
         FROM agents ORDER BY name ASC",
    )?;
    let rows = stmt
        .query_map([], |row| {
            let tier_str: String = row.get(4)?;
            Ok(Agent {
                id: row.get(0)?,
                name: row.get(1)?,
                profile_name: row.get(2)?,
                role: row.get(3)?,
                tier: AgentTier::parse(&tier_str).unwrap_or(AgentTier::Light),
                requires_approval: row.get::<_, i64>(5)? != 0,
                availability: row.get(6)?,
                current_assignment_id: row.get(7)?,
                auth_token: row.get(8)?,
                last_seen_at: row.get(9)?,
                created_at: row.get(10)?,
                updated_at: row.get(11)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

#[allow(clippy::too_many_arguments)]
pub fn upsert_agent(
    conn: &Connection,
    id: &str,
    name: &str,
    role: &str,
    tier: AgentTier,
    requires_approval: bool,
    auth_token: &str,
) -> Result<Agent, StorageError> {
    let now = now_utc();
    conn.execute(
        "INSERT INTO agents (id, name, role, tier, requires_approval, availability, auth_token, last_seen_at, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 'available', ?6, ?7, ?7, ?7)
         ON CONFLICT(name) DO UPDATE SET
           role = excluded.role,
           tier = excluded.tier,
           requires_approval = excluded.requires_approval,
           availability = 'available',
           last_seen_at = excluded.last_seen_at,
           updated_at = excluded.updated_at",
        params![
            id,
            name,
            role,
            tier.as_str(),
            if requires_approval { 1 } else { 0 },
            auth_token,
            now
        ],
    )?;

    conn.execute(
        "INSERT OR IGNORE INTO agent_cursors (agent_id, last_seen_plain_id, updated_at)
         SELECT id, 0, ?1 FROM agents WHERE name = ?2",
        params![now, name],
    )?;

    Ok(get_agent_by_name(conn, name)?.expect("upserted agent must exist"))
}

#[allow(clippy::too_many_arguments)]
pub fn upsert_runtime_session(
    conn: &Connection,
    id: &str,
    agent_id: &str,
    tmux_session: &str,
    tmux_window: &str,
    tmux_pane: &str,
    tmux_pane_id: &str,
    tmux_target: &str,
    pane_pid: Option<i64>,
    current_command: Option<&str>,
    runtime_state: &str,
    last_state_source: &str,
) -> Result<(), StorageError> {
    let now = now_utc();
    conn.execute(
        "INSERT INTO runtime_sessions (
            id, agent_id, backend, tmux_session, tmux_window, tmux_pane, tmux_pane_id,
            tmux_target, pane_pid, current_command, runtime_state, last_state_source,
            last_activity_at, reconciled_at
         ) VALUES (?1, ?2, 'tmux', ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12)
         ON CONFLICT(agent_id) DO UPDATE SET
            tmux_session = excluded.tmux_session,
            tmux_window = excluded.tmux_window,
            tmux_pane = excluded.tmux_pane,
            tmux_pane_id = excluded.tmux_pane_id,
            tmux_target = excluded.tmux_target,
            pane_pid = excluded.pane_pid,
            current_command = excluded.current_command,
            runtime_state = excluded.runtime_state,
            last_state_source = excluded.last_state_source,
            last_activity_at = excluded.last_activity_at,
            reconciled_at = excluded.reconciled_at",
        params![
            id,
            agent_id,
            tmux_session,
            tmux_window,
            tmux_pane,
            tmux_pane_id,
            tmux_target,
            pane_pid,
            current_command,
            runtime_state,
            last_state_source,
            now
        ],
    )?;
    Ok(())
}

pub fn get_runtime_session_by_agent_id(
    conn: &Connection,
    agent_id: &str,
) -> Result<Option<RuntimeSession>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT id, agent_id, backend, tmux_session, tmux_window, tmux_pane, tmux_pane_id,
                tmux_target, pane_pid, current_command, runtime_state, last_state_source,
                last_activity_at, reconciled_at
         FROM runtime_sessions WHERE agent_id = ?1",
    )?;
    let row = stmt
        .query_row(params![agent_id], |row| {
            Ok(RuntimeSession {
                id: row.get(0)?,
                agent_id: row.get(1)?,
                backend: row.get(2)?,
                tmux_session: row.get(3)?,
                tmux_window: row.get(4)?,
                tmux_pane: row.get(5)?,
                tmux_pane_id: row.get(6)?,
                tmux_target: row.get(7)?,
                pane_pid: row.get(8)?,
                current_command: row.get(9)?,
                runtime_state: row.get(10)?,
                last_state_source: row.get(11)?,
                last_activity_at: row.get(12)?,
                reconciled_at: row.get(13)?,
            })
        })
        .optional()?;
    Ok(row)
}

pub fn list_runtime_sessions(conn: &Connection) -> Result<Vec<RuntimeSession>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT id, agent_id, backend, tmux_session, tmux_window, tmux_pane, tmux_pane_id,
                tmux_target, pane_pid, current_command, runtime_state, last_state_source,
                last_activity_at, reconciled_at
         FROM runtime_sessions",
    )?;
    let rows = stmt
        .query_map([], |row| {
            Ok(RuntimeSession {
                id: row.get(0)?,
                agent_id: row.get(1)?,
                backend: row.get(2)?,
                tmux_session: row.get(3)?,
                tmux_window: row.get(4)?,
                tmux_pane: row.get(5)?,
                tmux_pane_id: row.get(6)?,
                tmux_target: row.get(7)?,
                pane_pid: row.get(8)?,
                current_command: row.get(9)?,
                runtime_state: row.get(10)?,
                last_state_source: row.get(11)?,
                last_activity_at: row.get(12)?,
                reconciled_at: row.get(13)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn update_runtime_state(
    conn: &Connection,
    agent_id: &str,
    runtime_state: &str,
    source: &str,
    current_command: Option<&str>,
) -> Result<(), StorageError> {
    let now = now_utc();
    conn.execute(
        "UPDATE runtime_sessions
         SET runtime_state = ?1,
             last_state_source = ?2,
             current_command = COALESCE(?3, current_command),
             reconciled_at = ?4
         WHERE agent_id = ?5",
        params![runtime_state, source, current_command, now, agent_id],
    )?;
    Ok(())
}
