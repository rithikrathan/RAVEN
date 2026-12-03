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

pub fn add_ticket_comment(
    conn: &Connection,
    ticket_id: i64,
    author_name: &str,
    body: &str,
) -> Result<i64, StorageError> {
    let now = now_utc();
    conn.execute(
        "INSERT INTO ticket_comments (ticket_id, author_name, body, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![ticket_id, author_name, body, now],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn create_investigation_task(
    conn: &Connection,
    ticket_id: i64,
    layer_num: i64,
    title: &str,
    scope_prompt: &str,
    assigned_agent_id: Option<&str>,
    depends_on_task_id: Option<i64>,
) -> Result<i64, StorageError> {
    let now = now_utc();
    conn.execute(
        "INSERT INTO investigation_tasks (
            ticket_id, layer_num, title, scope_prompt, assigned_agent_id,
            depends_on_task_id, status, created_at, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'pending', ?7, ?7)",
        params![
            ticket_id,
            layer_num,
            title,
            scope_prompt,
            assigned_agent_id,
            depends_on_task_id,
            now
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn submit_investigation_report(
    conn: &Connection,
    task_id: i64,
    ticket_id: i64,
    author_agent_id: Option<&str>,
    report_markdown: &str,
    evidence_refs_json: &str,
) -> Result<i64, StorageError> {
    let now = now_utc();
    conn.execute(
        "INSERT INTO investigation_reports (
            task_id, ticket_id, author_agent_id, report_markdown, evidence_refs_json, created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            task_id,
            ticket_id,
            author_agent_id,
            report_markdown,
            evidence_refs_json,
            now
        ],
    )?;
    conn.execute(
        "UPDATE investigation_tasks SET status = 'awaiting_review', updated_at = ?1 WHERE id = ?2",
        params![now, task_id],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn save_plan_draft(
    conn: &Connection,
    ticket_id: i64,
    author_name: &str,
    markdown_body: &str,
    structured_json: &str,
) -> Result<(i64, i64), StorageError> {
    let now = now_utc();
    conn.execute(
        "INSERT OR IGNORE INTO plans (ticket_id, active_version, created_at) VALUES (?1, 1, ?2)",
        params![ticket_id, now],
    )?;
    let plan_id: i64 = conn.query_row(
        "SELECT id FROM plans WHERE ticket_id = ?1",
        params![ticket_id],
        |row| row.get(0),
    )?;
    let max_ver: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM plan_versions WHERE plan_id = ?1",
        params![plan_id],
        |row| row.get(0),
    )?;

    if max_ver == 0 {
        conn.execute(
            "INSERT INTO plan_versions (plan_id, version, author_name, markdown_body, structured_json, status, created_at)
             VALUES (?1, 1, ?2, ?3, ?4, 'draft', ?5)",
            params![plan_id, author_name, markdown_body, structured_json, now],
        )?;
        return Ok((plan_id, 1));
    }

    let latest_status: String = conn.query_row(
        "SELECT status FROM plan_versions WHERE plan_id = ?1 AND version = ?2",
        params![plan_id, max_ver],
        |row| row.get(0),
    )?;
    if latest_status == "draft" {
        conn.execute(
            "UPDATE plan_versions SET markdown_body = ?1, structured_json = ?2 WHERE plan_id = ?3 AND version = ?4",
            params![markdown_body, structured_json, plan_id, max_ver],
        )?;
        Ok((plan_id, max_ver))
    } else {
        let next_ver = max_ver + 1;
        conn.execute(
            "INSERT INTO plan_versions (plan_id, version, author_name, markdown_body, structured_json, status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'draft', ?6)",
            params![plan_id, next_ver, author_name, markdown_body, structured_json, now],
        )?;
        conn.execute(
            "UPDATE plans SET active_version = ?1, approved_version = NULL WHERE id = ?2",
            params![next_ver, plan_id],
        )?;
        Ok((plan_id, next_ver))
    }
}

pub fn create_assignment(
    conn: &Connection,
    ticket_id: i64,
    agent_id: &str,
    subtask_title: &str,
    prompt: &str,
    status: &str,
) -> Result<i64, StorageError> {
    let now = now_utc();
    conn.execute(
        "INSERT INTO assignments (ticket_id, agent_id, subtask_title, prompt, status, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
        params![ticket_id, agent_id, subtask_title, prompt, status, now],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn record_review(
    conn: &Connection,
    ticket_id: i64,
    assignment_id: Option<i64>,
    reviewer_name: &str,
    decision: &str,
    reasoning: &str,
    failed_criteria_json: &str,
    evidence_refs_json: &str,
) -> Result<i64, StorageError> {
    let now = now_utc();
    conn.execute(
        "INSERT INTO review_records (
            ticket_id, assignment_id, reviewer_name, decision, reasoning,
            failed_criteria_json, evidence_refs_json, created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            ticket_id,
            assignment_id,
            reviewer_name,
            decision,
            reasoning,
            failed_criteria_json,
            evidence_refs_json,
            now
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn list_ticket_history(
    conn: &Connection,
    ticket_id: i64,
) -> Result<Vec<serde_json::Value>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT id, actor_name, event_type, from_value, to_value, metadata_json, created_at
         FROM ticket_history WHERE ticket_id = ?1 ORDER BY id ASC",
    )?;
    let rows = stmt
        .query_map(params![ticket_id], |row| {
            Ok(serde_json::json!({
                "id": row.get::<_, i64>(0)?,
                "actor_name": row.get::<_, String>(1)?,
                "event_type": row.get::<_, String>(2)?,
                "from_value": row.get::<_, Option<String>>(3)?,
                "to_value": row.get::<_, Option<String>>(4)?,
                "metadata_json": row.get::<_, String>(5)?,
                "created_at": row.get::<_, String>(6)?,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn list_ticket_comments(
    conn: &Connection,
    ticket_id: i64,
) -> Result<Vec<serde_json::Value>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT id, author_name, body, created_at
         FROM ticket_comments WHERE ticket_id = ?1 ORDER BY id ASC",
    )?;
    let rows = stmt
        .query_map(params![ticket_id], |row| {
            Ok(serde_json::json!({
                "id": row.get::<_, i64>(0)?,
                "author_name": row.get::<_, String>(1)?,
                "body": row.get::<_, String>(2)?,
                "created_at": row.get::<_, String>(3)?,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn list_investigation_tasks(
    conn: &Connection,
    ticket_id: i64,
) -> Result<Vec<serde_json::Value>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT id, layer_num, title, scope_prompt, assigned_agent_id, depends_on_task_id, status, created_at, updated_at
         FROM investigation_tasks WHERE ticket_id = ?1 ORDER BY layer_num ASC, id ASC",
    )?;
    let rows = stmt
        .query_map(params![ticket_id], |row| {
            Ok(serde_json::json!({
                "id": row.get::<_, i64>(0)?,
                "layer_num": row.get::<_, i64>(1)?,
                "title": row.get::<_, String>(2)?,
                "scope_prompt": row.get::<_, String>(3)?,
                "assigned_agent_id": row.get::<_, Option<String>>(4)?,
                "depends_on_task_id": row.get::<_, Option<i64>>(5)?,
                "status": row.get::<_, String>(6)?,
                "created_at": row.get::<_, String>(7)?,
                "updated_at": row.get::<_, String>(8)?,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn list_investigation_reports(
    conn: &Connection,
    ticket_id: i64,
) -> Result<Vec<serde_json::Value>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT id, task_id, author_agent_id, report_markdown, verdict, checker_reasoning,
                failed_criteria_json, evidence_refs_json, created_at, reviewed_at
         FROM investigation_reports WHERE ticket_id = ?1 ORDER BY id DESC",
    )?;
    let rows = stmt
        .query_map(params![ticket_id], |row| {
            Ok(serde_json::json!({
                "id": row.get::<_, i64>(0)?,
                "task_id": row.get::<_, i64>(1)?,
                "author_agent_id": row.get::<_, Option<String>>(2)?,
                "report_markdown": row.get::<_, String>(3)?,
                "verdict": row.get::<_, Option<String>>(4)?,
                "checker_reasoning": row.get::<_, Option<String>>(5)?,
                "failed_criteria_json": row.get::<_, String>(6)?,
                "evidence_refs_json": row.get::<_, String>(7)?,
                "created_at": row.get::<_, String>(8)?,
                "reviewed_at": row.get::<_, Option<String>>(9)?,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn approve_investigation_task(
    conn: &Connection,
    task_id: i64,
    scope_prompt_override: Option<&str>,
) -> Result<(), StorageError> {
    let now = now_utc();
    conn.execute(
        "UPDATE investigation_tasks
         SET status = 'approved',
             scope_prompt = COALESCE(?1, scope_prompt),
             updated_at = ?2
         WHERE id = ?3",
        params![scope_prompt_override, now, task_id],
    )?;
    Ok(())
}

pub fn record_investigation_verdict(
    conn: &Connection,
    task_id: i64,
    report_id: Option<i64>,
    checker_agent_id: Option<&str>,
    verdict: &str,
    reasoning: &str,
    failed_criteria_json: &str,
) -> Result<(), StorageError> {
    let now = now_utc();
    if let Some(rid) = report_id {
        conn.execute(
            "UPDATE investigation_reports
             SET verdict = ?1, checker_agent_id = ?2, checker_reasoning = ?3,
                 failed_criteria_json = ?4, reviewed_at = ?5
             WHERE id = ?6",
            params![
                verdict,
                checker_agent_id,
                reasoning,
                failed_criteria_json,
                now,
                rid
            ],
        )?;
    } else {
        conn.execute(
            "UPDATE investigation_reports
             SET verdict = ?1, checker_agent_id = ?2, checker_reasoning = ?3,
                 failed_criteria_json = ?4, reviewed_at = ?5
             WHERE id = (SELECT id FROM investigation_reports WHERE task_id = ?6 ORDER BY id DESC LIMIT 1)",
            params![
                verdict,
                checker_agent_id,
                reasoning,
                failed_criteria_json,
                now,
                task_id
            ],
        )?;
    }
    let next_task_status = match verdict {
        "sufficient" | "escalate_planner" => "approved_complete",
        "needs_deeper_layer" => "needs_deeper_layer",
        _ => "failed",
    };
    conn.execute(
        "UPDATE investigation_tasks SET status = ?1, updated_at = ?2 WHERE id = ?3",
        params![next_task_status, now, task_id],
    )?;
    Ok(())
}

pub fn get_plan_bundle(
    conn: &Connection,
    ticket_id: i64,
) -> Result<Option<serde_json::Value>, StorageError> {
    let plan: Option<(i64, i64, Option<i64>)> = conn
        .query_row(
            "SELECT id, active_version, approved_version FROM plans WHERE ticket_id = ?1",
            params![ticket_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((plan_id, active_version, approved_version)) = plan else {
        return Ok(None);
    };

    let mut vstmt = conn.prepare(
        "SELECT id, version, author_name, markdown_body, structured_json, status, created_at
         FROM plan_versions WHERE plan_id = ?1 ORDER BY version DESC",
    )?;
    let versions = vstmt
        .query_map(params![plan_id], |row| {
            Ok(serde_json::json!({
                "id": row.get::<_, i64>(0)?,
                "version": row.get::<_, i64>(1)?,
                "author_name": row.get::<_, String>(2)?,
                "markdown_body": row.get::<_, String>(3)?,
                "structured_json": row.get::<_, String>(4)?,
                "status": row.get::<_, String>(5)?,
                "created_at": row.get::<_, String>(6)?,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let mut cstmt = conn.prepare(
        "SELECT pc.id, pc.plan_version_id, pc.author_name, pc.section_key, pc.line_number,
                pc.comment_text, pc.resolved, pc.created_at
         FROM plan_comments pc
         JOIN plan_versions pv ON pv.id = pc.plan_version_id
         WHERE pv.plan_id = ?1
         ORDER BY pc.id ASC",
    )?;
    let comments = cstmt
        .query_map(params![plan_id], |row| {
            Ok(serde_json::json!({
                "id": row.get::<_, i64>(0)?,
                "plan_version_id": row.get::<_, i64>(1)?,
                "author_name": row.get::<_, String>(2)?,
                "section_key": row.get::<_, Option<String>>(3)?,
                "line_number": row.get::<_, Option<i64>>(4)?,
                "comment_text": row.get::<_, String>(5)?,
                "resolved": row.get::<_, i64>(6)? != 0,
                "created_at": row.get::<_, String>(7)?,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    Ok(Some(serde_json::json!({
        "id": plan_id,
        "active_version": active_version,
        "approved_version": approved_version,
        "versions": versions,
        "comments": comments,
    })))
}

pub fn add_plan_comment(
    conn: &Connection,
    plan_version_id: i64,
    author_name: &str,
    section_key: Option<&str>,
    line_number: Option<i64>,
    comment_text: &str,
) -> Result<i64, StorageError> {
    let now = now_utc();
    conn.execute(
        "INSERT INTO plan_comments (
            plan_version_id, author_name, section_key, line_number, comment_text, resolved, created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)",
        params![
            plan_version_id,
            author_name,
            section_key,
            line_number,
            comment_text,
            now
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn get_plan_version_markdown(
    conn: &Connection,
    ticket_id: i64,
    version: i64,
) -> Result<Option<String>, StorageError> {
    conn.query_row(
        "SELECT pv.markdown_body
         FROM plan_versions pv
         JOIN plans p ON p.id = pv.plan_id
         WHERE p.ticket_id = ?1 AND pv.version = ?2",
        params![ticket_id, version],
        |row| row.get(0),
    )
    .optional()
    .map_err(Into::into)
}

pub fn add_assignment_dependency(
    conn: &Connection,
    assignment_id: i64,
    depends_on_id: i64,
) -> Result<(), StorageError> {
    conn.execute(
        "INSERT OR IGNORE INTO assignment_dependencies (assignment_id, depends_on_assignment_id)
         VALUES (?1, ?2)",
        params![assignment_id, depends_on_id],
    )?;
    Ok(())
}

pub fn are_assignment_deps_completed(
    conn: &Connection,
    assignment_id: i64,
) -> Result<bool, StorageError> {
    let uncompleted: i64 = conn.query_row(
        "SELECT COUNT(*)
         FROM assignment_dependencies ad
         JOIN assignments a ON a.id = ad.depends_on_assignment_id
         WHERE ad.assignment_id = ?1 AND a.status != 'completed'",
        params![assignment_id],
        |row| row.get(0),
    )?;
    Ok(uncompleted == 0)
}

pub fn list_assignments_for_ticket(
    conn: &Connection,
    ticket_id: i64,
) -> Result<Vec<serde_json::Value>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT a.id, a.ticket_id, a.plan_version_id, a.agent_id, ag.name, a.subtask_title,
                a.prompt, a.status, a.created_at, a.updated_at
         FROM assignments a
         JOIN agents ag ON ag.id = a.agent_id
         WHERE a.ticket_id = ?1
         ORDER BY a.id ASC",
    )?;
    let rows = stmt
        .query_map(params![ticket_id], |row| {
            Ok(serde_json::json!({
                "id": row.get::<_, i64>(0)?,
                "ticket_id": row.get::<_, i64>(1)?,
                "plan_version_id": row.get::<_, Option<i64>>(2)?,
                "agent_id": row.get::<_, String>(3)?,
                "agent_name": row.get::<_, String>(4)?,
                "subtask_title": row.get::<_, String>(5)?,
                "prompt": row.get::<_, String>(6)?,
                "status": row.get::<_, String>(7)?,
                "created_at": row.get::<_, String>(8)?,
                "updated_at": row.get::<_, String>(9)?,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn create_execution_run(
    conn: &Connection,
    assignment_id: i64,
    agent_id: &str,
) -> Result<(i64, i64), StorageError> {
    let now = now_utc();
    let max_attempt: i64 = conn.query_row(
        "SELECT COALESCE(MAX(attempt_num), 0) FROM execution_runs WHERE assignment_id = ?1",
        params![assignment_id],
        |row| row.get(0),
    )?;
    let attempt = max_attempt + 1;
    conn.execute(
        "INSERT INTO execution_runs (assignment_id, agent_id, attempt_num, status, started_at)
         VALUES (?1, ?2, ?3, 'running', ?4)",
        params![assignment_id, agent_id, attempt, now],
    )?;
    let run_id = conn.last_insert_rowid();
    conn.execute(
        "UPDATE agents SET current_assignment_id = ?1, updated_at = ?2 WHERE id = ?3",
        params![assignment_id, now, agent_id],
    )?;
    Ok((run_id, attempt))
}

pub fn complete_latest_execution_run(
    conn: &Connection,
    assignment_id: i64,
    agent_id: &str,
    status: &str,
    summary: &str,
) -> Result<Option<i64>, StorageError> {
    let now = now_utc();
    let run_id: Option<i64> = conn
        .query_row(
            "SELECT id FROM execution_runs WHERE assignment_id = ?1 ORDER BY attempt_num DESC LIMIT 1",
            params![assignment_id],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(rid) = run_id {
        conn.execute(
            "UPDATE execution_runs SET status = ?1, result_summary = ?2, ended_at = ?3 WHERE id = ?4",
            params![status, summary, now, rid],
        )?;
    }
    conn.execute(
        "UPDATE agents SET current_assignment_id = NULL, updated_at = ?1 WHERE id = ?2 AND current_assignment_id = ?3",
        params![now, agent_id, assignment_id],
    )?;
    Ok(run_id)
}

pub fn insert_test_result(
    conn: &Connection,
    ticket_id: i64,
    assignment_id: Option<i64>,
    execution_run_id: Option<i64>,
    command: &str,
    exit_code: i64,
    passed: bool,
    output_excerpt: &str,
) -> Result<(), StorageError> {
    let now = now_utc();
    conn.execute(
        "INSERT INTO test_results (
            ticket_id, assignment_id, execution_run_id, command, exit_code, passed, output_excerpt, recorded_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            ticket_id,
            assignment_id,
            execution_run_id,
            command,
            exit_code,
            if passed { 1 } else { 0 },
            output_excerpt,
            now
        ],
    )?;
    Ok(())
}

pub fn upsert_workspace(
    conn: &Connection,
    ticket_id: i64,
    assignment_id: i64,
    agent_id: &str,
    path: &str,
    git_branch: &str,
    base_commit: &str,
    lifecycle_state: &str,
) -> Result<i64, StorageError> {
    let now = now_utc();
    conn.execute(
        "INSERT INTO workspaces (
            ticket_id, assignment_id, agent_id, path, git_branch, base_commit, lifecycle_state, created_at, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)
         ON CONFLICT(assignment_id) DO UPDATE SET
            path = excluded.path,
            git_branch = excluded.git_branch,
            base_commit = excluded.base_commit,
            lifecycle_state = excluded.lifecycle_state,
            updated_at = excluded.updated_at",
        params![
            ticket_id,
            assignment_id,
            agent_id,
            path,
            git_branch,
            base_commit,
            lifecycle_state,
            now
        ],
    )?;
    let ws_id: i64 = conn.query_row(
        "SELECT id FROM workspaces WHERE assignment_id = ?1",
        params![assignment_id],
        |row| row.get(0),
    )?;
    conn.execute(
        "INSERT INTO workspace_history (workspace_id, event, details_json, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![ws_id, lifecycle_state, "{}", now],
    )?;
    Ok(ws_id)
}

pub fn list_workspaces_for_ticket(
    conn: &Connection,
    ticket_id: i64,
) -> Result<Vec<serde_json::Value>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT id, assignment_id, agent_id, path, git_branch, base_commit, head_commit, lifecycle_state, created_at, updated_at
         FROM workspaces WHERE ticket_id = ?1 ORDER BY id ASC",
    )?;
    let rows = stmt
        .query_map(params![ticket_id], |row| {
            Ok(serde_json::json!({
                "id": row.get::<_, i64>(0)?,
                "assignment_id": row.get::<_, i64>(1)?,
                "agent_id": row.get::<_, String>(2)?,
                "path": row.get::<_, String>(3)?,
                "git_branch": row.get::<_, String>(4)?,
                "base_commit": row.get::<_, String>(5)?,
                "head_commit": row.get::<_, Option<String>>(6)?,
                "lifecycle_state": row.get::<_, String>(7)?,
                "created_at": row.get::<_, String>(8)?,
                "updated_at": row.get::<_, String>(9)?,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn list_reviews_for_ticket(
    conn: &Connection,
    ticket_id: i64,
) -> Result<Vec<serde_json::Value>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT id, assignment_id, reviewer_name, decision, reasoning, failed_criteria_json, evidence_refs_json, created_at
         FROM review_records WHERE ticket_id = ?1 ORDER BY id DESC",
    )?;
    let rows = stmt
        .query_map(params![ticket_id], |row| {
            Ok(serde_json::json!({
                "id": row.get::<_, i64>(0)?,
                "assignment_id": row.get::<_, Option<i64>>(1)?,
                "reviewer_name": row.get::<_, String>(2)?,
                "decision": row.get::<_, String>(3)?,
                "reasoning": row.get::<_, String>(4)?,
                "failed_criteria_json": row.get::<_, String>(5)?,
                "evidence_refs_json": row.get::<_, String>(6)?,
                "created_at": row.get::<_, String>(7)?,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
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
