//! Messaging, cursor, attachment, notification, and injection audit repository.

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::storage::StorageError;
use crate::storage::repos::agents_repo::now_utc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageRecord {
    pub id: i64,
    pub routing_type: String,
    pub sender_type: String,
    pub sender_name: String,
    pub abstract_text: String,
    pub body: String,
    pub priority: String,
    pub reply_to_id: Option<i64>,
    pub ticket_id: Option<i64>,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttachmentRecord {
    pub id: String,
    pub sha256: String,
    pub original_filename: String,
    pub mime_type: String,
    pub extension: String,
    pub size_bytes: i64,
    pub storage_rel_path: String,
    pub uploaded_by: String,
    pub created_at: String,
}

#[allow(clippy::too_many_arguments)]
pub fn insert_message(
    conn: &Connection,
    routing_type: &str,
    sender_type: &str,
    sender_name: &str,
    abstract_text: &str,
    body: &str,
    priority: &str,
    reply_to_id: Option<i64>,
    ticket_id: Option<i64>,
) -> Result<MessageRecord, StorageError> {
    let now = now_utc();
    conn.execute(
        "INSERT INTO messages (
            routing_type, sender_type, sender_name, abstract, body, priority,
            reply_to_id, ticket_id, status, created_at, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'routed', ?9, ?9)",
        params![
            routing_type,
            sender_type,
            sender_name,
            abstract_text,
            body,
            priority,
            reply_to_id,
            ticket_id,
            now
        ],
    )?;
    let id = conn.last_insert_rowid();
    Ok(MessageRecord {
        id,
        routing_type: routing_type.to_string(),
        sender_type: sender_type.to_string(),
        sender_name: sender_name.to_string(),
        abstract_text: abstract_text.to_string(),
        body: body.to_string(),
        priority: priority.to_string(),
        reply_to_id,
        ticket_id,
        status: "routed".to_string(),
        created_at: now.clone(),
        updated_at: now,
    })
}

pub fn insert_recipient(
    conn: &Connection,
    message_id: i64,
    agent_id: &str,
    delivery_state: &str,
) -> Result<(), StorageError> {
    conn.execute(
        "INSERT INTO message_recipients (message_id, agent_id, delivery_state)
         VALUES (?1, ?2, ?3)",
        params![message_id, agent_id, delivery_state],
    )?;
    Ok(())
}

pub fn insert_attachment(conn: &Connection, rec: &AttachmentRecord) -> Result<(), StorageError> {
    conn.execute(
        "INSERT OR IGNORE INTO attachments (
            id, sha256, original_filename, mime_type, extension,
            size_bytes, storage_rel_path, uploaded_by, created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            rec.id,
            rec.sha256,
            rec.original_filename,
            rec.mime_type,
            rec.extension,
            rec.size_bytes,
            rec.storage_rel_path,
            rec.uploaded_by,
            rec.created_at
        ],
    )?;
    Ok(())
}

pub fn get_attachment(
    conn: &Connection,
    attachment_id: &str,
) -> Result<Option<AttachmentRecord>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT id, sha256, original_filename, mime_type, extension, size_bytes,
                storage_rel_path, uploaded_by, created_at
         FROM attachments WHERE id = ?1",
    )?;
    let row = stmt
        .query_row(params![attachment_id], |row| {
            Ok(AttachmentRecord {
                id: row.get(0)?,
                sha256: row.get(1)?,
                original_filename: row.get(2)?,
                mime_type: row.get(3)?,
                extension: row.get(4)?,
                size_bytes: row.get(5)?,
                storage_rel_path: row.get(6)?,
                uploaded_by: row.get(7)?,
                created_at: row.get(8)?,
            })
        })
        .optional()?;
    Ok(row)
}

pub fn link_message_attachment(
    conn: &Connection,
    message_id: i64,
    attachment_id: &str,
) -> Result<(), StorageError> {
    conn.execute(
        "INSERT OR IGNORE INTO message_attachments (message_id, attachment_id) VALUES (?1, ?2)",
        params![message_id, attachment_id],
    )?;
    Ok(())
}

pub fn get_cursor(conn: &Connection, agent_id: &str) -> Result<i64, StorageError> {
    let val = conn
        .query_row(
            "SELECT last_seen_plain_id FROM agent_cursors WHERE agent_id = ?1",
            params![agent_id],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or(0);
    Ok(val)
}

pub fn advance_cursor(
    conn: &Connection,
    agent_id: &str,
    last_seen_plain_id: i64,
) -> Result<(), StorageError> {
    let now = now_utc();
    conn.execute(
        "INSERT INTO agent_cursors (agent_id, last_seen_plain_id, updated_at)
         VALUES (?1, ?2, ?3)
         ON CONFLICT(agent_id) DO UPDATE SET
           last_seen_plain_id = MAX(last_seen_plain_id, excluded.last_seen_plain_id),
           updated_at = excluded.updated_at",
        params![agent_id, last_seen_plain_id, now],
    )?;
    Ok(())
}

pub fn list_top_mentions_for_agent(
    conn: &Connection,
    agent_id: &str,
) -> Result<Vec<MessageRecord>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT m.id, m.routing_type, m.sender_type, m.sender_name, m.abstract, m.body,
                m.priority, m.reply_to_id, m.ticket_id, m.status, m.created_at, m.updated_at
         FROM messages m
         JOIN message_recipients mr ON mr.message_id = m.id
         WHERE mr.agent_id = ?1
           AND m.routing_type = 'mention'
           AND m.status != 'retracted'
           AND mr.delivery_state IN ('pending', 'delivered')
         ORDER BY CASE m.priority WHEN 'override' THEN 0 WHEN 'high' THEN 1 ELSE 2 END, m.id ASC",
    )?;
    let rows = stmt
        .query_map(params![agent_id], map_message_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn mark_mentions_delivered(
    conn: &Connection,
    agent_id: &str,
    message_ids: &[i64],
) -> Result<(), StorageError> {
    let now = now_utc();
    for &id in message_ids {
        conn.execute(
            "UPDATE message_recipients
             SET delivery_state = 'delivered', seen_at = COALESCE(seen_at, ?1)
             WHERE message_id = ?2 AND agent_id = ?3 AND delivery_state = 'pending'",
            params![now, id, agent_id],
        )?;
    }
    Ok(())
}

pub fn list_plain_after(
    conn: &Connection,
    after_id: i64,
    limit: i64,
) -> Result<Vec<MessageRecord>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT id, routing_type, sender_type, sender_name, abstract, body,
                priority, reply_to_id, ticket_id, status, created_at, updated_at
         FROM messages
         WHERE routing_type = 'plain' AND status != 'retracted' AND id > ?1
         ORDER BY id ASC
         LIMIT ?2",
    )?;
    let rows = stmt
        .query_map(params![after_id, limit], map_message_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn list_recent_messages(
    conn: &Connection,
    before_id: Option<i64>,
    limit: i64,
) -> Result<Vec<MessageRecord>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT id, routing_type, sender_type, sender_name, abstract, body,
                priority, reply_to_id, ticket_id, status, created_at, updated_at
         FROM messages
         WHERE (?1 IS NULL OR id < ?1)
         ORDER BY id DESC
         LIMIT ?2",
    )?;
    let mut rows = stmt
        .query_map(params![before_id, limit], map_message_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.reverse();
    Ok(rows)
}

pub fn ack_mentions(
    conn: &Connection,
    agent_id: &str,
    message_ids: &[i64],
) -> Result<usize, StorageError> {
    let now = now_utc();
    let mut updated = 0usize;
    for &id in message_ids {
        let count = conn.execute(
            "UPDATE message_recipients
             SET delivery_state = 'acked', acked_at = ?1
             WHERE message_id = ?2 AND agent_id = ?3 AND delivery_state != 'rejected'",
            params![now, id, agent_id],
        )?;
        updated += count;
    }
    Ok(updated)
}

pub fn verify_recipient_ownership(
    conn: &Connection,
    agent_id: &str,
    message_ids: &[i64],
) -> Result<Vec<i64>, StorageError> {
    let mut unauthorized = Vec::new();
    for &id in message_ids {
        let exists: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM message_recipients WHERE message_id = ?1 AND agent_id = ?2",
                params![id, agent_id],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            unauthorized.push(id);
        }
    }
    Ok(unauthorized)
}

pub fn mark_notifications_dispatched(
    conn: &Connection,
    target_agent_id: &str,
) -> Result<usize, StorageError> {
    let now = now_utc();
    let count = conn.execute(
        "UPDATE notification_requests
         SET status = 'dispatched', dispatched_at = ?1
         WHERE target_agent_id = ?2 AND status = 'pending'",
        params![now, target_agent_id],
    )?;
    Ok(count)
}

pub fn update_gated_recipients_for_message(
    conn: &Connection,
    message_id: i64,
    new_state: &str,
) -> Result<Vec<(String, String)>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT mr.agent_id, a.name
         FROM message_recipients mr
         JOIN agents a ON a.id = mr.agent_id
         WHERE mr.message_id = ?1 AND mr.delivery_state = 'gated_approval'",
    )?;
    let targets = stmt
        .query_map(params![message_id], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<Vec<(String, String)>>>()?;

    conn.execute(
        "UPDATE message_recipients SET delivery_state = ?1
         WHERE message_id = ?2 AND delivery_state = 'gated_approval'",
        params![new_state, message_id],
    )?;
    Ok(targets)
}

pub fn count_pending_inbox_for_agent(
    conn: &Connection,
    agent_id: &str,
) -> Result<i64, StorageError> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*)
         FROM message_recipients mr
         JOIN messages m ON m.id = mr.message_id
         WHERE mr.agent_id = ?1
           AND m.status != 'retracted'
           AND mr.delivery_state IN ('pending', 'delivered')",
        params![agent_id],
        |row| row.get(0),
    )?;
    Ok(count)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalInjectionAuditRecord {
    pub id: i64,
    pub target_agent_id: String,
    pub target_agent_name: Option<String>,
    pub operator_name: String,
    pub injected_text: String,
    pub tmux_target: String,
    pub delivered: bool,
    pub rejection_reason: Option<String>,
    pub created_at: String,
}

pub fn list_terminal_injections(
    conn: &Connection,
    target_agent_name: Option<&str>,
    limit: i64,
) -> Result<Vec<TerminalInjectionAuditRecord>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT t.id, t.target_agent_id, a.name, t.operator_name, t.injected_text,
                t.tmux_target, t.delivered, t.rejection_reason, t.created_at
         FROM terminal_injections_audit t
         LEFT JOIN agents a ON a.id = t.target_agent_id
         WHERE (?1 IS NULL OR a.name = ?1)
         ORDER BY t.id DESC
         LIMIT ?2",
    )?;
    let rows = stmt
        .query_map(params![target_agent_name, limit], |row| {
            Ok(TerminalInjectionAuditRecord {
                id: row.get(0)?,
                target_agent_id: row.get(1)?,
                target_agent_name: row.get(2)?,
                operator_name: row.get(3)?,
                injected_text: row.get(4)?,
                tmux_target: row.get(5)?,
                delivered: row.get::<_, i64>(6)? != 0,
                rejection_reason: row.get(7)?,
                created_at: row.get(8)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn insert_terminal_injection_audit(
    conn: &Connection,
    target_agent_id: &str,
    operator_name: &str,
    injected_text: &str,
    tmux_target: &str,
    delivered: bool,
    rejection_reason: Option<&str>,
) -> Result<i64, StorageError> {
    let now = now_utc();
    conn.execute(
        "INSERT INTO terminal_injections_audit (
            target_agent_id, operator_name, injected_text, tmux_target,
            delivered, rejection_reason, created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            target_agent_id,
            operator_name,
            injected_text,
            tmux_target,
            if delivered { 1 } else { 0 },
            rejection_reason,
            now
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn insert_notification_request(
    conn: &Connection,
    target_agent_id: &str,
    requested_by: &str,
    source_type: &str,
    source_ref_id: Option<&str>,
    priority: &str,
) -> Result<i64, StorageError> {
    let now = now_utc();
    conn.execute(
        "INSERT INTO notification_requests (
            target_agent_id, requested_by, source_type, source_ref_id,
            priority, status, created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, 'pending', ?6)",
        params![
            target_agent_id,
            requested_by,
            source_type,
            source_ref_id,
            priority,
            now
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn edit_message(
    conn: &Connection,
    message_id: i64,
    abstract_text: Option<&str>,
    body: Option<&str>,
    priority: Option<&str>,
) -> Result<Option<MessageRecord>, StorageError> {
    let now = now_utc();
    conn.execute(
        "UPDATE messages
         SET abstract = COALESCE(?1, abstract),
             body = COALESCE(?2, body),
             priority = COALESCE(?3, priority),
             status = 'updated',
             updated_at = ?4
         WHERE id = ?5 AND status != 'retracted'",
        params![abstract_text, body, priority, now, message_id],
    )?;
    conn.execute(
        "UPDATE message_recipients
         SET delivery_state = 'pending', acked_at = NULL
         WHERE message_id = ?1 AND delivery_state = 'acked'",
        params![message_id],
    )?;
    get_message(conn, message_id)
}

pub fn retract_message(
    conn: &Connection,
    message_id: i64,
) -> Result<Option<MessageRecord>, StorageError> {
    let now = now_utc();
    conn.execute(
        "UPDATE messages SET status = 'retracted', updated_at = ?1 WHERE id = ?2",
        params![now, message_id],
    )?;
    conn.execute(
        "UPDATE notification_requests
         SET status = 'cancelled'
         WHERE source_type = 'mention' AND source_ref_id = ?1 AND status = 'pending'",
        params![message_id.to_string()],
    )?;
    get_message(conn, message_id)
}

pub fn get_message(
    conn: &Connection,
    message_id: i64,
) -> Result<Option<MessageRecord>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT id, routing_type, sender_type, sender_name, abstract, body,
                priority, reply_to_id, ticket_id, status, created_at, updated_at
         FROM messages WHERE id = ?1",
    )?;
    let row = stmt
        .query_row(params![message_id], map_message_row)
        .optional()?;
    Ok(row)
}

pub fn list_agent_messages_virtual(
    conn: &Connection,
    agent_id: &str,
    agent_name: &str,
    view: &str,
    before_id: Option<i64>,
    limit: i64,
) -> Result<Vec<MessageRecord>, StorageError> {
    let sql = match view {
        "outbox" => {
            "SELECT id, routing_type, sender_type, sender_name, abstract, body,
                    priority, reply_to_id, ticket_id, status, created_at, updated_at
             FROM messages
             WHERE sender_name = ?2 AND status != 'retracted' AND (?3 IS NULL OR id < ?3)
             ORDER BY id DESC LIMIT ?4"
        }
        "all" => {
            "SELECT DISTINCT m.id, m.routing_type, m.sender_type, m.sender_name, m.abstract, m.body,
                    m.priority, m.reply_to_id, m.ticket_id, m.status, m.created_at, m.updated_at
             FROM messages m
             LEFT JOIN message_recipients mr ON mr.message_id = m.id AND mr.agent_id = ?1
             WHERE m.status != 'retracted'
               AND (m.sender_name = ?2 OR m.routing_type = 'plain' OR (m.routing_type = 'mention' AND mr.agent_id = ?1 AND mr.delivery_state != 'gated_approval'))
               AND (?3 IS NULL OR m.id < ?3)
             ORDER BY m.id DESC LIMIT ?4"
        }
        _ => {
            "SELECT DISTINCT m.id, m.routing_type, m.sender_type, m.sender_name, m.abstract, m.body,
                    m.priority, m.reply_to_id, m.ticket_id, m.status, m.created_at, m.updated_at
             FROM messages m
             LEFT JOIN message_recipients mr ON mr.message_id = m.id AND mr.agent_id = ?1
             WHERE m.status != 'retracted'
               AND (m.routing_type = 'plain' OR (m.routing_type = 'mention' AND mr.agent_id = ?1 AND mr.delivery_state != 'gated_approval'))
               AND (?3 IS NULL OR m.id < ?3)
             ORDER BY m.id DESC LIMIT ?4"
        }
    };
    let mut stmt = conn.prepare(sql)?;
    let mut rows = stmt
        .query_map(
            params![agent_id, agent_name, before_id, limit],
            map_message_row,
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.reverse();
    Ok(rows)
}

pub fn clear_all_messages(conn: &Connection) -> Result<usize, StorageError> {
    conn.execute("DELETE FROM message_recipients", [])?;
    conn.execute("DELETE FROM message_attachments", [])?;
    let count = conn.execute("DELETE FROM messages", [])?;
    Ok(count)
}

fn map_message_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<MessageRecord> {
    Ok(MessageRecord {
        id: row.get(0)?,
        routing_type: row.get(1)?,
        sender_type: row.get(2)?,
        sender_name: row.get(3)?,
        abstract_text: row.get(4)?,
        body: row.get(5)?,
        priority: row.get(6)?,
        reply_to_id: row.get(7)?,
        ticket_id: row.get(8)?,
        status: row.get(9)?,
        created_at: row.get(10)?,
        updated_at: row.get(11)?,
    })
}
