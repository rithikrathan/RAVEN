//! Transactional outbox (`pending_events`), WebSocket `stream_events`, and `evidence_events`.

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use crate::storage::StorageError;
use crate::storage::repos::agents_repo::now_utc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingEvent {
    pub id: i64,
    pub event_kind: String,
    pub coalesce_key: Option<String>,
    pub payload_json: String,
    pub status: String,
    pub attempts: i64,
    pub next_attempt_at: String,
    pub last_error: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamEvent {
    pub seq: i64,
    pub event_type: String,
    pub entity_type: String,
    pub entity_id: String,
    pub payload_json: String,
    pub created_at: String,
}

pub fn enqueue_pending_event(
    conn: &Connection,
    event_kind: &str,
    coalesce_key: Option<&str>,
    payload_json: &str,
) -> Result<i64, StorageError> {
    if let Some(key) = coalesce_key {
        let existing: Option<i64> = conn
            .query_row(
                "SELECT id FROM pending_events
                 WHERE coalesce_key = ?1 AND status IN ('pending', 'processing')
                 LIMIT 1",
                params![key],
                |row| row.get(0),
            )
            .ok();
        if let Some(id) = existing {
            return Ok(id);
        }
    }

    let now = now_utc();
    conn.execute(
        "INSERT INTO pending_events (
            event_kind, coalesce_key, payload_json, status, attempts, next_attempt_at, created_at
         ) VALUES (?1, ?2, ?3, 'pending', 0, ?4, ?4)",
        params![event_kind, coalesce_key, payload_json, now],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn claim_due_pending_events(
    conn: &Connection,
    limit: i64,
) -> Result<Vec<PendingEvent>, StorageError> {
    let now = now_utc();
    let mut stmt = conn.prepare(
        "SELECT id, event_kind, coalesce_key, payload_json, status, attempts,
                next_attempt_at, last_error, created_at
         FROM pending_events
         WHERE status = 'pending' AND next_attempt_at <= ?1
         ORDER BY id ASC
         LIMIT ?2",
    )?;
    let rows = stmt
        .query_map(params![now, limit], |row| {
            Ok(PendingEvent {
                id: row.get(0)?,
                event_kind: row.get(1)?,
                coalesce_key: row.get(2)?,
                payload_json: row.get(3)?,
                status: row.get(4)?,
                attempts: row.get(5)?,
                next_attempt_at: row.get(6)?,
                last_error: row.get(7)?,
                created_at: row.get(8)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    for row in &rows {
        conn.execute(
            "UPDATE pending_events SET status = 'processing' WHERE id = ?1",
            params![row.id],
        )?;
    }

    Ok(rows)
}

pub fn mark_pending_event_done(conn: &Connection, id: i64) -> Result<(), StorageError> {
    conn.execute(
        "UPDATE pending_events SET status = 'done' WHERE id = ?1",
        params![id],
    )?;
    Ok(())
}

pub fn reschedule_pending_event(
    conn: &Connection,
    id: i64,
    attempts: i64,
    next_attempt_at: &str,
    last_error: &str,
) -> Result<(), StorageError> {
    conn.execute(
        "UPDATE pending_events
         SET status = 'pending', attempts = ?1, next_attempt_at = ?2, last_error = ?3
         WHERE id = ?4",
        params![attempts, next_attempt_at, last_error, id],
    )?;
    Ok(())
}

pub fn mark_pending_event_dead_letter(
    conn: &Connection,
    id: i64,
    last_error: &str,
) -> Result<(), StorageError> {
    conn.execute(
        "UPDATE pending_events SET status = 'dead_letter', last_error = ?1 WHERE id = ?2",
        params![last_error, id],
    )?;
    Ok(())
}

pub fn reset_processing_events_on_boot(conn: &Connection) -> Result<usize, StorageError> {
    let count = conn.execute(
        "UPDATE pending_events SET status = 'pending' WHERE status = 'processing'",
        [],
    )?;
    Ok(count)
}

pub fn append_stream_event(
    conn: &Connection,
    event_type: &str,
    entity_type: &str,
    entity_id: &str,
    payload_json: &str,
) -> Result<StreamEvent, StorageError> {
    let now = now_utc();
    conn.execute(
        "INSERT INTO stream_events (event_type, entity_type, entity_id, payload_json, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![event_type, entity_type, entity_id, payload_json, now],
    )?;
    let seq = conn.last_insert_rowid();
    Ok(StreamEvent {
        seq,
        event_type: event_type.to_string(),
        entity_type: entity_type.to_string(),
        entity_id: entity_id.to_string(),
        payload_json: payload_json.to_string(),
        created_at: now,
    })
}

pub fn list_stream_events_after(
    conn: &Connection,
    after_seq: i64,
    limit: i64,
) -> Result<Vec<StreamEvent>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT seq, event_type, entity_type, entity_id, payload_json, created_at
         FROM stream_events
         WHERE seq > ?1
         ORDER BY seq ASC
         LIMIT ?2",
    )?;
    let rows = stmt
        .query_map(params![after_seq, limit], |row| {
            Ok(StreamEvent {
                seq: row.get(0)?,
                event_type: row.get(1)?,
                entity_type: row.get(2)?,
                entity_id: row.get(3)?,
                payload_json: row.get(4)?,
                created_at: row.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

#[allow(clippy::too_many_arguments)]
pub fn insert_evidence_event_ignore_dup(
    conn: &Connection,
    dedup_key: &str,
    event_type: &str,
    agent_id: Option<&str>,
    ticket_id: Option<i64>,
    assignment_id: Option<i64>,
    tool_name: Option<&str>,
    args_redacted_json: &str,
    result_summary: Option<&str>,
    observed_at: &str,
) -> Result<bool, StorageError> {
    let now = now_utc();
    let changed = conn.execute(
        "INSERT OR IGNORE INTO evidence_events (
            dedup_key, event_type, agent_id, ticket_id, assignment_id,
            tool_name, args_redacted_json, result_summary, observed_at, ingested_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            dedup_key,
            event_type,
            agent_id,
            ticket_id,
            assignment_id,
            tool_name,
            args_redacted_json,
            result_summary,
            observed_at,
            now
        ],
    )?;
    Ok(changed > 0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvidenceEventRecord {
    pub id: i64,
    pub event_type: String,
    pub agent_id: Option<String>,
    pub ticket_id: Option<i64>,
    pub assignment_id: Option<i64>,
    pub tool_name: Option<String>,
    pub args_redacted_json: String,
    pub result_summary: Option<String>,
    pub observed_at: String,
    pub ingested_at: String,
}

pub fn list_evidence_events(
    conn: &Connection,
    ticket_id: Option<i64>,
    agent_id: Option<&str>,
    event_type: Option<&str>,
    limit: i64,
) -> Result<Vec<EvidenceEventRecord>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT id, event_type, agent_id, ticket_id, assignment_id, tool_name,
                args_redacted_json, result_summary, observed_at, ingested_at
         FROM evidence_events
         WHERE (?1 IS NULL OR ticket_id = ?1)
           AND (?2 IS NULL OR agent_id = ?2)
           AND (?3 IS NULL OR event_type = ?3)
         ORDER BY id DESC
         LIMIT ?4",
    )?;
    let rows = stmt
        .query_map(params![ticket_id, agent_id, event_type, limit], |row| {
            Ok(EvidenceEventRecord {
                id: row.get(0)?,
                event_type: row.get(1)?,
                agent_id: row.get(2)?,
                ticket_id: row.get(3)?,
                assignment_id: row.get(4)?,
                tool_name: row.get(5)?,
                args_redacted_json: row.get(6)?,
                result_summary: row.get(7)?,
                observed_at: row.get(8)?,
                ingested_at: row.get(9)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}
