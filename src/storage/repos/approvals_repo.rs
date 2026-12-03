//! Approval requests and immutable decisions repository.

use rusqlite::{Connection, OptionalExtension, params};

use crate::domain::approvals::ApprovalRequest;
use crate::storage::StorageError;
use crate::storage::repos::agents_repo::now_utc;

pub fn create_approval_request(
    conn: &Connection,
    operation_type: &str,
    target_entity_type: &str,
    target_entity_id: &str,
    target_version: Option<i64>,
    requested_by: &str,
    summary: &str,
    payload_snapshot_json: &str,
) -> Result<ApprovalRequest, StorageError> {
    let now = now_utc();
    conn.execute(
        "INSERT INTO approval_requests (
            operation_type, target_entity_type, target_entity_id, target_version,
            requested_by, summary, payload_snapshot_json, status, created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'pending', ?8)",
        params![
            operation_type,
            target_entity_type,
            target_entity_id,
            target_version,
            requested_by,
            summary,
            payload_snapshot_json,
            now
        ],
    )?;
    let id = conn.last_insert_rowid();
    Ok(ApprovalRequest {
        id,
        operation_type: operation_type.to_string(),
        target_entity_type: target_entity_type.to_string(),
        target_entity_id: target_entity_id.to_string(),
        target_version,
        requested_by: requested_by.to_string(),
        summary: summary.to_string(),
        payload_snapshot_json: payload_snapshot_json.to_string(),
        status: "pending".to_string(),
        created_at: now,
    })
}

pub fn list_pending_approvals(conn: &Connection) -> Result<Vec<ApprovalRequest>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT id, operation_type, target_entity_type, target_entity_id, target_version,
                requested_by, summary, payload_snapshot_json, status, created_at
         FROM approval_requests
         WHERE status = 'pending'
         ORDER BY created_at ASC, id ASC",
    )?;
    let rows = stmt
        .query_map([], |row| {
            Ok(ApprovalRequest {
                id: row.get(0)?,
                operation_type: row.get(1)?,
                target_entity_type: row.get(2)?,
                target_entity_id: row.get(3)?,
                target_version: row.get(4)?,
                requested_by: row.get(5)?,
                summary: row.get(6)?,
                payload_snapshot_json: row.get(7)?,
                status: row.get(8)?,
                created_at: row.get(9)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn get_approval_request(
    conn: &Connection,
    request_id: i64,
) -> Result<Option<ApprovalRequest>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT id, operation_type, target_entity_type, target_entity_id, target_version,
                requested_by, summary, payload_snapshot_json, status, created_at
         FROM approval_requests WHERE id = ?1",
    )?;
    let row = stmt
        .query_row(params![request_id], |row| {
            Ok(ApprovalRequest {
                id: row.get(0)?,
                operation_type: row.get(1)?,
                target_entity_type: row.get(2)?,
                target_entity_id: row.get(3)?,
                target_version: row.get(4)?,
                requested_by: row.get(5)?,
                summary: row.get(6)?,
                payload_snapshot_json: row.get(7)?,
                status: row.get(8)?,
                created_at: row.get(9)?,
            })
        })
        .optional()?;
    Ok(row)
}

pub fn record_decision(
    conn: &Connection,
    request_id: i64,
    decision: &str,
    decided_by: &str,
    note: Option<&str>,
) -> Result<(), StorageError> {
    let now = now_utc();
    conn.execute(
        "INSERT INTO approval_decisions (request_id, decision, decided_by, note, decided_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![request_id, decision, decided_by, note, now],
    )?;
    conn.execute(
        "UPDATE approval_requests SET status = ?1 WHERE id = ?2",
        params![decision, request_id],
    )?;
    Ok(())
}
