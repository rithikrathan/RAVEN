//! Ticket, investigation, plan, assignment, execution run, and review repository.

use rusqlite::{Connection, OptionalExtension, params};

use crate::domain::ticketing::Ticket;
use crate::storage::StorageError;
use crate::storage::repos::agents_repo::now_utc;

#[allow(clippy::too_many_arguments)]
pub fn create_ticket(
    conn: &Connection,
    title: &str,
    description: &str,
    acceptance_criteria_json: &str,
    labels_json: &str,
    priority: &str,
    created_by: &str,
    deadline_at: Option<&str>,
) -> Result<Ticket, StorageError> {
    let now = now_utc();
    conn.execute(
        "INSERT INTO tickets (
            title, description, acceptance_criteria_json, labels_json,
            priority, status, created_by, deadline_at, created_at, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, 'open', ?6, ?7, ?8, ?8)",
        params![
            title,
            description,
            acceptance_criteria_json,
            labels_json,
            priority,
            created_by,
            deadline_at,
            now
        ],
    )?;
    let id = conn.last_insert_rowid();
    Ok(get_ticket(conn, id)?.expect("inserted ticket must exist"))
}

pub fn get_ticket(conn: &Connection, ticket_id: i64) -> Result<Option<Ticket>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT id, title, description, acceptance_criteria_json, labels_json, priority,
                complexity, status, previous_status, owner_agent_id, created_by,
                initial_statement, investigation_plan_json, current_layer, deadline_at,
                created_at, updated_at
         FROM tickets WHERE id = ?1",
    )?;
    let row = stmt
        .query_row(params![ticket_id], map_ticket_row)
        .optional()?;
    Ok(row)
}

pub fn list_tickets(conn: &Connection, status: Option<&str>) -> Result<Vec<Ticket>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT id, title, description, acceptance_criteria_json, labels_json, priority,
                complexity, status, previous_status, owner_agent_id, created_by,
                initial_statement, investigation_plan_json, current_layer, deadline_at,
                created_at, updated_at
         FROM tickets
         WHERE (?1 IS NULL OR status = ?1)
         ORDER BY updated_at DESC, id DESC",
    )?;
    let rows = stmt
        .query_map(params![status], map_ticket_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn append_ticket_history(
    conn: &Connection,
    ticket_id: i64,
    actor_name: &str,
    event_type: &str,
    from_value: Option<&str>,
    to_value: Option<&str>,
    metadata_json: &str,
) -> Result<(), StorageError> {
    let now = now_utc();
    conn.execute(
        "INSERT INTO ticket_history (
            ticket_id, actor_name, event_type, from_value, to_value, metadata_json, created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            ticket_id,
            actor_name,
            event_type,
            from_value,
            to_value,
            metadata_json,
            now
        ],
    )?;
    Ok(())
}

fn map_ticket_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Ticket> {
    Ok(Ticket {
        id: row.get(0)?,
        title: row.get(1)?,
        description: row.get(2)?,
        acceptance_criteria_json: row.get(3)?,
        labels_json: row.get(4)?,
        priority: row.get(5)?,
        complexity: row.get(6)?,
        status: row.get(7)?,
        previous_status: row.get(8)?,
        owner_agent_id: row.get(9)?,
        created_by: row.get(10)?,
        initial_statement: row.get(11)?,
        investigation_plan_json: row.get(12)?,
        current_layer: row.get(13)?,
        deadline_at: row.get(14)?,
        created_at: row.get(15)?,
        updated_at: row.get(16)?,
    })
}
