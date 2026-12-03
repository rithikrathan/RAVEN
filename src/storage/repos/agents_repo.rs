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
             last_activity_at = CASE WHEN ?2 = 'hook' THEN ?4 ELSE last_activity_at END,
             reconciled_at = ?4
         WHERE agent_id = ?5",
        params![runtime_state, source, current_command, now, agent_id],
    )?;
    Ok(())
}

pub fn update_reconciled_pane(
    conn: &Connection,
    agent_id: &str,
    tmux_session: &str,
    tmux_window: &str,
    tmux_pane: &str,
    tmux_pane_id: &str,
    tmux_target: &str,
    pane_pid: Option<i64>,
    current_command: Option<&str>,
    runtime_state: &str,
) -> Result<(), StorageError> {
    let now = now_utc();
    conn.execute(
        "UPDATE runtime_sessions
         SET tmux_session = ?1,
             tmux_window = ?2,
             tmux_pane = ?3,
             tmux_pane_id = ?4,
             tmux_target = ?5,
             pane_pid = COALESCE(?6, pane_pid),
             current_command = COALESCE(?7, current_command),
             runtime_state = ?8,
             last_state_source = 'probe',
             reconciled_at = ?9
         WHERE agent_id = ?10",
        params![
            tmux_session,
            tmux_window,
            tmux_pane,
            tmux_pane_id,
            tmux_target,
            pane_pid,
            current_command,
            runtime_state,
            now,
            agent_id
        ],
    )?;
    Ok(())
}

pub fn get_agent_by_id(conn: &Connection, id: &str) -> Result<Option<Agent>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT id, name, profile_name, role, tier, requires_approval, availability,
                current_assignment_id, auth_token, last_seen_at, created_at, updated_at
         FROM agents WHERE id = ?1",
    )?;
    let row = stmt
        .query_row(params![id], |row| {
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

pub fn get_agent_by_pane_id(
    conn: &Connection,
    pane_id: &str,
) -> Result<Option<Agent>, StorageError> {
    let agent_id: Option<String> = conn
        .query_row(
            "SELECT agent_id FROM runtime_sessions WHERE tmux_pane_id = ?1 LIMIT 1",
            params![pane_id],
            |row| row.get(0),
        )
        .optional()?;
    match agent_id {
        Some(id) => get_agent_by_id(conn, &id),
        None => Ok(None),
    }
}

pub fn set_agent_availability(
    conn: &Connection,
    agent_id: &str,
    availability: &str,
) -> Result<(), StorageError> {
    let now = now_utc();
    conn.execute(
        "UPDATE agents SET availability = ?1, updated_at = ?2 WHERE id = ?3",
        params![availability, now, agent_id],
    )?;
    Ok(())
}

pub fn delete_agent_by_name(conn: &Connection, name: &str) -> Result<bool, StorageError> {
    let changed = conn.execute("DELETE FROM agents WHERE name = ?1", params![name])?;
    Ok(changed > 0)
}

pub fn upsert_subagent_node(
    conn: &Connection,
    id: &str,
    parent_agent_id: &str,
    ticket_id: Option<i64>,
    investigation_task_id: Option<i64>,
    name: &str,
    role: &str,
) -> Result<(), StorageError> {
    let now = now_utc();
    conn.execute(
        "INSERT INTO subagent_nodes (
            id, parent_agent_id, ticket_id, investigation_task_id, name, role, status, started_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'running', ?7)
         ON CONFLICT(id) DO UPDATE SET status = 'running'",
        params![
            id,
            parent_agent_id,
            ticket_id,
            investigation_task_id,
            name,
            role,
            now
        ],
    )?;
    Ok(())
}

pub fn complete_subagent_node(
    conn: &Connection,
    id: &str,
    status: &str,
) -> Result<(), StorageError> {
    let now = now_utc();
    conn.execute(
        "UPDATE subagent_nodes SET status = ?1, ended_at = ?2 WHERE id = ?3",
        params![status, now, id],
    )?;
    Ok(())
}

pub fn list_subagent_nodes(
    conn: &Connection,
    parent_agent_id: &str,
) -> Result<Vec<crate::domain::agents::SubagentNode>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT id, parent_agent_id, ticket_id, investigation_task_id, name, role, status, started_at, ended_at
         FROM subagent_nodes WHERE parent_agent_id = ?1 ORDER BY started_at DESC",
    )?;
    let rows = stmt
        .query_map(params![parent_agent_id], |row| {
            Ok(crate::domain::agents::SubagentNode {
                id: row.get(0)?,
                parent_agent_id: row.get(1)?,
                ticket_id: row.get(2)?,
                investigation_task_id: row.get(3)?,
                name: row.get(4)?,
                role: row.get(5)?,
                status: row.get(6)?,
                started_at: row.get(7)?,
                ended_at: row.get(8)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn get_profile_cli_type(
    conn: &Connection,
    profile_name: &str,
) -> Result<Option<String>, StorageError> {
    conn.query_row(
        "SELECT cli_type FROM agent_profiles WHERE name = ?1",
        params![profile_name],
        |row| row.get(0),
    )
    .optional()
    .map_err(Into::into)
}

pub fn upsert_agent_profile_cli(
    conn: &Connection,
    profile_name: &str,
    role: &str,
    tier: AgentTier,
    cli_type: &str,
    requires_approval: bool,
) -> Result<(), StorageError> {
    let now = now_utc();
    conn.execute(
        "INSERT INTO agent_profiles (name, role, tier, cli_type, requires_approval, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(name) DO UPDATE SET
           role = excluded.role,
           tier = excluded.tier,
           cli_type = excluded.cli_type,
           requires_approval = excluded.requires_approval",
        params![
            profile_name,
            role,
            tier.as_str(),
            cli_type,
            if requires_approval { 1 } else { 0 },
            now
        ],
    )?;
    Ok(())
}

pub fn set_agent_profile(
    conn: &Connection,
    agent_id: &str,
    profile_name: &str,
) -> Result<(), StorageError> {
    conn.execute(
        "UPDATE agents SET profile_name = ?1 WHERE id = ?2",
        params![profile_name, agent_id],
    )?;
    Ok(())
}
