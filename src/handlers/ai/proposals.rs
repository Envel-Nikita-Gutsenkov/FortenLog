//! Dashboard change proposals for the AI assistant.
//!
//! The assistant never writes to `dashboards` directly: it creates pending
//! proposals. The user accepts or rejects them in the UI. Accepted changes can
//! be rolled back during a configurable window (default 60 minutes), unless the
//! dashboard was overwritten afterwards (detected by comparing the live row
//! with the accepted snapshot).

use super::context::parse_timestamp;
use super::tools::now_iso;
use chrono::{Duration, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

#[derive(Clone, Debug)]
pub struct DashboardRow {
    pub id: String,
    pub username: String,
    pub name: String,
    pub config: Value,
    pub project_id: Option<String>,
    pub created_at: String,
}

impl DashboardRow {
    pub fn to_json(&self, username: &str) -> Value {
        json!({
            "id": self.id,
            "username": if self.username.is_empty() { username } else { self.username.as_str() },
            "name": self.name,
            "config": self.config,
            "project_id": self.project_id,
            "created_at": self.created_at,
        })
    }
}

#[derive(Clone, Debug)]
pub struct NewProposal {
    pub kind: String,
    pub dashboard_id: String,
    pub dashboard_name: String,
    pub project_id: Option<String>,
    pub before_json: Option<String>,
    pub after_json: Option<String>,
    pub change_summary: String,
}

#[derive(Clone, Debug)]
pub struct ProposalError {
    pub status: u16,
    pub message: String,
}

impl ProposalError {
    pub fn new(status: u16, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }
}

const PROPOSAL_COLUMNS: &str = "id, username, chat_id, kind, dashboard_id, dashboard_name, project_id, before_json, after_json, change_summary, status, created_at, accepted_at, rejected_at, reverted_at, expires_at";

#[derive(Clone, Debug)]
struct ProposalRecord {
    id: String,
    username: String,
    chat_id: Option<String>,
    kind: String,
    dashboard_id: Option<String>,
    dashboard_name: Option<String>,
    project_id: Option<String>,
    before_json: Option<String>,
    after_json: Option<String>,
    change_summary: Option<String>,
    status: String,
    created_at: String,
    accepted_at: Option<String>,
    rejected_at: Option<String>,
    reverted_at: Option<String>,
    expires_at: Option<String>,
}

fn map_record(row: &rusqlite::Row) -> rusqlite::Result<ProposalRecord> {
    Ok(ProposalRecord {
        id: row.get(0)?,
        username: row.get(1)?,
        chat_id: row.get(2)?,
        kind: row.get(3)?,
        dashboard_id: row.get(4)?,
        dashboard_name: row.get(5)?,
        project_id: row.get(6)?,
        before_json: row.get(7)?,
        after_json: row.get(8)?,
        change_summary: row.get(9)?,
        status: row.get(10)?,
        created_at: row.get(11)?,
        accepted_at: row.get(12)?,
        rejected_at: row.get(13)?,
        reverted_at: row.get(14)?,
        expires_at: row.get(15)?,
    })
}

pub fn load_dashboard_row(
    conn: &Connection,
    id: &str,
    username: &str,
) -> Result<Option<DashboardRow>, String> {
    load_dashboard_row_inner(conn, id, Some(username))
}

fn load_dashboard_row_any(conn: &Connection, id: &str) -> Result<Option<DashboardRow>, String> {
    load_dashboard_row_inner(conn, id, None)
}

fn load_dashboard_row_inner(
    conn: &Connection,
    id: &str,
    username: Option<&str>,
) -> Result<Option<DashboardRow>, String> {
    const SELECT: &str = "SELECT id, username, name, config, project_id, created_at FROM dashboards WHERE id = ?1";
    let map_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<(String, String, String, String, Option<String>, Option<String>)> {
        let config_raw: String = row.get(3)?;
        let created_at: Option<String> = row.get(5)?;
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            config_raw,
            row.get::<_, Option<String>>(4)?,
            created_at,
        ))
    };
    let parsed = match username {
        Some(user) => conn
            .query_row(
                &format!("{} AND username = ?2", SELECT),
                params![id, user],
                map_row,
            )
            .optional(),
        None => conn.query_row(SELECT, params![id], map_row).optional(),
    }
    .map_err(|e| format!("failed to load dashboard: {}", e))?;
    Ok(parsed.map(|(id, username, name, config_raw, project_id, created_at)| DashboardRow {
        id,
        username,
        name,
        config: serde_json::from_str(&config_raw).unwrap_or_else(|_| json!([])),
        project_id,
        created_at: created_at.unwrap_or_default(),
    }))
}

fn parse_board_snapshot(value: &Value) -> BoardSnapshot {
    BoardSnapshot {
        name: value
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        project_id: value
            .get("project_id")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        config: value.get("config").cloned().unwrap_or_else(|| json!([])),
        created_at: value
            .get("created_at")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
    }
}

struct BoardSnapshot {
    name: String,
    project_id: Option<String>,
    config: Value,
    created_at: Option<String>,
}

fn snapshot_matches(row: &DashboardRow, snap: &BoardSnapshot) -> bool {
    row.name == snap.name && row.project_id == snap.project_id && row.config == snap.config
}

fn parse_json_column(raw: &Option<String>) -> Result<Option<Value>, ProposalError> {
    match raw {
        None => Ok(None),
        Some(text) => serde_json::from_str::<Value>(text)
            .map(Some)
            .map_err(|_| ProposalError::new(409, "proposal contains invalid JSON data")),
    }
}

fn proposal_to_json(rec: &ProposalRecord) -> Value {
    let rollback_available = rec.status == "accepted"
        && rec
            .expires_at
            .as_deref()
            .and_then(parse_timestamp)
            .map(|expires| expires > Utc::now())
            .unwrap_or(false);
    let before = rec
        .before_json
        .as_deref()
        .and_then(|s| serde_json::from_str::<Value>(s).ok());
    let after = rec
        .after_json
        .as_deref()
        .and_then(|s| serde_json::from_str::<Value>(s).ok());
    json!({
        "id": rec.id,
        "chat_id": rec.chat_id,
        "kind": rec.kind,
        "dashboard_id": rec.dashboard_id,
        "dashboard_name": rec.dashboard_name,
        "project_id": rec.project_id,
        "change_summary": rec.change_summary,
        "status": rec.status,
        "created_at": rec.created_at,
        "accepted_at": rec.accepted_at,
        "rejected_at": rec.rejected_at,
        "reverted_at": rec.reverted_at,
        "expires_at": rec.expires_at,
        "rollback_available": rollback_available,
        "before": before,
        "after": after,
    })
}

pub fn create_proposal(
    conn: &Connection,
    np: &NewProposal,
    chat_id: &str,
) -> Result<Value, String> {
    let id = uuid::Uuid::new_v4().to_string();
    let now = now_iso();
    let summary: String = np.change_summary.chars().take(500).collect();
    let inserted = conn
        .execute(
            "INSERT INTO ai_proposals (id, username, chat_id, kind, dashboard_id, dashboard_name, project_id, before_json, after_json, change_summary, status, created_at)
             SELECT ?1, username, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'pending', ?10
             FROM ai_chats WHERE id = ?2",
            params![
                id,
                chat_id,
                np.kind,
                np.dashboard_id,
                np.dashboard_name,
                np.project_id,
                np.before_json,
                np.after_json,
                summary,
                now
            ],
        )
        .map_err(|e| format!("failed to create proposal: {}", e))?;
    if inserted == 0 {
        return Err(format!("chat '{}' was not found", chat_id));
    }
    Ok(json!({
        "id": id,
        "proposal_id": id,
        "kind": np.kind,
        "dashboard_id": np.dashboard_id,
        "dashboard_name": np.dashboard_name,
        "project_id": np.project_id,
        "change_summary": summary,
        "status": "pending",
        "created_at": now,
    }))
}

pub fn list_proposals(
    conn: &Connection,
    username: &str,
    status: Option<&str>,
    chat_id: Option<&str>,
) -> Result<Vec<Value>, String> {
    let mut sql = format!(
        "SELECT {} FROM ai_proposals WHERE username = ?1",
        PROPOSAL_COLUMNS
    );
    let mut values: Vec<String> = vec![username.to_string()];
    if let Some(status) = status {
        values.push(status.to_string());
        sql.push_str(&format!(" AND status = ?{}", values.len()));
    }
    if let Some(chat_id) = chat_id {
        values.push(chat_id.to_string());
        sql.push_str(&format!(" AND chat_id = ?{}", values.len()));
    }
    sql.push_str(" ORDER BY created_at DESC, rowid DESC LIMIT 200");
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| format!("failed to list proposals: {}", e))?;
    let params_ref: Vec<&dyn rusqlite::ToSql> = values.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
    let rows = stmt
        .query_map(params_ref.as_slice(), map_record)
        .map_err(|e| format!("failed to query proposals: {}", e))?;
    let mut out = Vec::new();
    for row in rows {
        if let Ok(rec) = row {
            out.push(proposal_to_json(&rec));
        }
    }
    Ok(out)
}

/// Proposals created in a chat at or after `since` (used to return the
/// proposals produced by one assistant turn in the same shape as the API).
pub fn list_proposals_since(
    conn: &Connection,
    username: &str,
    chat_id: &str,
    since: &str,
) -> Result<Vec<Value>, String> {
    let sql = format!(
        "SELECT {} FROM ai_proposals WHERE username = ?1 AND chat_id = ?2 AND created_at >= ?3 ORDER BY created_at ASC, rowid ASC",
        PROPOSAL_COLUMNS
    );
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| format!("failed to list proposals: {}", e))?;
    let rows = stmt
        .query_map(params![username, chat_id, since], map_record)
        .map_err(|e| format!("failed to query proposals: {}", e))?;
    Ok(rows.filter_map(|r| r.ok()).map(|rec| proposal_to_json(&rec)).collect())
}

fn load_owned_proposal(
    conn: &Connection,
    username: &str,
    id: &str,
) -> Result<ProposalRecord, ProposalError> {
    let sql = format!(
        "SELECT {} FROM ai_proposals WHERE id = ?1 AND username = ?2",
        PROPOSAL_COLUMNS
    );
    conn.query_row(&sql, params![id, username], map_record)
        .optional()
        .map_err(|e| ProposalError::new(500, format!("failed to load proposal: {}", e)))?
        .ok_or_else(|| ProposalError::new(404, "proposal not found"))
}

pub fn accept_proposal(
    conn: &Connection,
    username: &str,
    id: &str,
    rollback_minutes: u32,
) -> Result<Value, ProposalError> {
    let rec = load_owned_proposal(conn, username, id)?;
    if rec.status != "pending" {
        return Err(ProposalError::new(
            409,
            format!("proposal is not pending (current status: {})", rec.status),
        ));
    }
    let now = Utc::now();
    if let Some(created) = parse_timestamp(&rec.created_at) {
        if created + Duration::hours(24) < now {
            let _ = conn.execute(
                "UPDATE ai_proposals SET status = 'expired' WHERE id = ?1 AND username = ?2",
                params![id, username],
            );
            return Err(ProposalError::new(409, "proposal has expired; ask the assistant to regenerate it"));
        }
    }
    if rec.kind != "dashboard" {
        return Err(ProposalError::new(400, format!("unsupported proposal kind '{}'", rec.kind)));
    }
    let dashboard_id = rec
        .dashboard_id
        .clone()
        .ok_or_else(|| ProposalError::new(409, "proposal has no dashboard id"))?;

    let after_value = parse_json_column(&rec.after_json)?;
    let before_value = parse_json_column(&rec.before_json)?;
    let live = load_dashboard_row_any(conn, &dashboard_id)
        .map_err(|e| ProposalError::new(500, e))?;

    if let Some(existing) = &live {
        if existing.username != rec.username {
            return Err(ProposalError::new(
                409,
                "dashboard belongs to another user and cannot be modified",
            ));
        }
    }

    let tx = conn
        .unchecked_transaction()
        .map_err(|e| ProposalError::new(500, format!("failed to start transaction: {}", e)))?;

    let before_snapshot_json: Option<String> = if let Some(after) = after_value {
        let snap = parse_board_snapshot(&after);
        match (&live, &before_value) {
            (Some(existing), Some(before)) => {
                if !snapshot_matches(existing, &parse_board_snapshot(before)) {
                    return Err(ProposalError::new(
                        409,
                        "dashboard was changed after this proposal was created; ask the assistant to regenerate the change",
                    ));
                }
            }
            (Some(_), None) => {
                return Err(ProposalError::new(
                    409,
                    "dashboard already exists; ask the assistant to regenerate the proposal",
                ));
            }
            (None, Some(_)) => {
                return Err(ProposalError::new(
                    409,
                    "dashboard no longer exists (it may have been deleted)",
                ));
            }
            (None, None) => {}
        }
        let live_snapshot_json = live
            .as_ref()
            .map(|row| serde_json::to_string(&row.to_json(&rec.username)).unwrap_or_default());
        if snap.name.trim().is_empty() {
            return Err(ProposalError::new(409, "proposal has an empty dashboard name"));
        }
        let config_json = serde_json::to_string(&snap.config)
            .map_err(|e| ProposalError::new(500, format!("failed to serialize config: {}", e)))?;
        match &live {
            Some(_) => {
                tx.execute(
                    "UPDATE dashboards SET name = ?1, config = ?2, project_id = ?3 WHERE id = ?4 AND username = ?5",
                    params![snap.name, config_json, snap.project_id, dashboard_id, rec.username],
                )
                .map_err(|e| ProposalError::new(500, format!("failed to update dashboard: {}", e)))?;
            }
            None => {
                let created_at = snap.created_at.unwrap_or_else(now_iso);
                tx.execute(
                    "INSERT INTO dashboards (id, username, name, config, project_id, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![dashboard_id, rec.username, snap.name, config_json, snap.project_id, created_at],
                )
                .map_err(|e| ProposalError::new(500, format!("failed to create dashboard: {}", e)))?;
            }
        }
        live_snapshot_json
    } else {
        // Delete proposal: the dashboard must still exist exactly as when proposed.
        let Some(existing) = &live else {
            return Err(ProposalError::new(409, "dashboard no longer exists"));
        };
        if let Some(before) = &before_value {
            if !snapshot_matches(existing, &parse_board_snapshot(before)) {
                return Err(ProposalError::new(
                    409,
                    "dashboard was changed after this proposal was created; ask the assistant to regenerate the change",
                ));
            }
        }
        let live_snapshot_json = Some(
            serde_json::to_string(&existing.to_json(&rec.username)).unwrap_or_default(),
        );
        tx.execute(
            "DELETE FROM dashboards WHERE id = ?1 AND username = ?2",
            params![dashboard_id, rec.username],
        )
        .map_err(|e| ProposalError::new(500, format!("failed to delete dashboard: {}", e)))?;
        live_snapshot_json
    };

    let accepted_at = now.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let expires_at = (now + Duration::minutes(rollback_minutes as i64))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    tx.execute(
        "UPDATE ai_proposals SET status = 'accepted', accepted_at = ?1, expires_at = ?2, before_json = ?3 WHERE id = ?4 AND username = ?5",
        params![accepted_at, expires_at, before_snapshot_json, id, username],
    )
    .map_err(|e| ProposalError::new(500, format!("failed to update proposal: {}", e)))?;
    tx.commit()
        .map_err(|e| ProposalError::new(500, format!("failed to commit proposal: {}", e)))?;

    let updated = load_owned_proposal(conn, username, id)?;
    Ok(proposal_to_json(&updated))
}

pub fn reject_proposal(conn: &Connection, username: &str, id: &str) -> Result<Value, ProposalError> {
    let rec = load_owned_proposal(conn, username, id)?;
    if rec.status != "pending" {
        return Err(ProposalError::new(
            409,
            format!("proposal is not pending (current status: {})", rec.status),
        ));
    }
    let now = now_iso();
    conn.execute(
        "UPDATE ai_proposals SET status = 'rejected', rejected_at = ?1 WHERE id = ?2 AND username = ?3",
        params![now, id, username],
    )
    .map_err(|e| ProposalError::new(500, format!("failed to reject proposal: {}", e)))?;
    let updated = load_owned_proposal(conn, username, id)?;
    Ok(proposal_to_json(&updated))
}

pub fn revert_proposal(conn: &Connection, username: &str, id: &str) -> Result<Value, ProposalError> {
    let rec = load_owned_proposal(conn, username, id)?;
    if rec.status != "accepted" {
        return Err(ProposalError::new(
            409,
            format!(
                "only accepted proposals can be rolled back (current status: {})",
                rec.status
            ),
        ));
    }
    let now = Utc::now();
    let expires = rec.expires_at.as_deref().and_then(parse_timestamp);
    match expires {
        Some(exp) if exp > now => {}
        _ => {
            let _ = conn.execute(
                "UPDATE ai_proposals SET status = 'expired' WHERE id = ?1 AND username = ?2",
                params![id, username],
            );
            return Err(ProposalError::new(
                409,
                "rollback window has expired; the change can no longer be reverted",
            ));
        }
    }
    let dashboard_id = rec
        .dashboard_id
        .clone()
        .ok_or_else(|| ProposalError::new(409, "proposal has no dashboard id"))?;

    let superseded = |reason: &str| -> ProposalError {
        let _ = conn.execute(
            "UPDATE ai_proposals SET status = 'superseded' WHERE id = ?1 AND username = ?2",
            params![id, username],
        );
        ProposalError::new(409, reason)
    };

    let after_value = parse_json_column(&rec.after_json)?;
    let before_value = parse_json_column(&rec.before_json)?;
    let live = load_dashboard_row_any(conn, &dashboard_id)
        .map_err(|e| ProposalError::new(500, e))?;
    if let Some(existing) = &live {
        if existing.username != rec.username {
            return Err(superseded(
                "dashboard belongs to another user; it cannot be rolled back",
            ));
        }
    }

    // Validate against the live dashboard before opening the transaction, so that
    // conflict markers (superseded) are persisted rather than rolled back with the tx.
    enum Rollback {
        Delete,
        Update(BoardSnapshot),
        Insert(BoardSnapshot),
    }
    let rollback = match (&after_value, &before_value) {
        (Some(after), before_opt) => {
            let after_snap = parse_board_snapshot(after);
            let Some(existing) = &live else {
                return Err(superseded(
                    "dashboard was deleted after the change was accepted; rollback is no longer possible",
                ));
            };
            if !snapshot_matches(existing, &after_snap) {
                return Err(superseded(
                    "dashboard was modified after the change was accepted; rollback is no longer possible",
                ));
            }
            match before_opt {
                // The proposal created this dashboard: revert removes it.
                None => Rollback::Delete,
                Some(before) => Rollback::Update(parse_board_snapshot(before)),
            }
        }
        (None, Some(before)) => {
            // The proposal deleted the dashboard: revert restores it.
            if live.is_some() {
                return Err(superseded(
                    "dashboard was recreated or changed after the deletion; rollback is no longer possible",
                ));
            }
            Rollback::Insert(parse_board_snapshot(before))
        }
        (None, None) => {
            return Err(ProposalError::new(409, "proposal has no data to roll back to"));
        }
    };

    let tx = conn
        .unchecked_transaction()
        .map_err(|e| ProposalError::new(500, format!("failed to start transaction: {}", e)))?;

    match rollback {
        Rollback::Delete => {
            tx.execute(
                "DELETE FROM dashboards WHERE id = ?1 AND username = ?2",
                params![dashboard_id, rec.username],
            )
            .map_err(|e| ProposalError::new(500, format!("failed to revert dashboard: {}", e)))?;
        }
        Rollback::Update(before_snap) => {
            let config_json = serde_json::to_string(&before_snap.config)
                .map_err(|e| ProposalError::new(500, format!("failed to serialize config: {}", e)))?;
            tx.execute(
                "UPDATE dashboards SET name = ?1, config = ?2, project_id = ?3 WHERE id = ?4 AND username = ?5",
                params![before_snap.name, config_json, before_snap.project_id, dashboard_id, rec.username],
            )
            .map_err(|e| ProposalError::new(500, format!("failed to revert dashboard: {}", e)))?;
        }
        Rollback::Insert(before_snap) => {
            let config_json = serde_json::to_string(&before_snap.config)
                .map_err(|e| ProposalError::new(500, format!("failed to serialize config: {}", e)))?;
            let created_at = before_snap.created_at.unwrap_or_else(now_iso);
            tx.execute(
                "INSERT INTO dashboards (id, username, name, config, project_id, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![dashboard_id, rec.username, before_snap.name, config_json, before_snap.project_id, created_at],
            )
            .map_err(|e| ProposalError::new(500, format!("failed to restore dashboard: {}", e)))?;
        }
    }

    let reverted_at = now.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    tx.execute(
        "UPDATE ai_proposals SET status = 'reverted', reverted_at = ?1 WHERE id = ?2 AND username = ?3",
        params![reverted_at, id, username],
    )
    .map_err(|e| ProposalError::new(500, format!("failed to update proposal: {}", e)))?;
    tx.commit()
        .map_err(|e| ProposalError::new(500, format!("failed to commit rollback: {}", e)))?;

    let updated = load_owned_proposal(conn, username, id)?;
    Ok(proposal_to_json(&updated))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::DbManager;

    fn temp_db() -> (DbManager, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("fl_prop_{}", uuid::Uuid::new_v4()));
        let db = DbManager::new(&dir).unwrap();
        (db, dir)
    }

    fn seed_user(conn: &Connection, username: &str) {
        conn.execute(
            "INSERT OR IGNORE INTO users (username, password_hash, is_admin) VALUES (?1, 'x', 0)",
            [username],
        )
        .unwrap();
        conn.execute(
            "INSERT OR IGNORE INTO ai_chats (id, username, title, created_at, updated_at) VALUES ('chat1', ?1, 't', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [username],
        )
        .unwrap();
    }

    fn create_board_proposal(_conn: &Connection, username: &str, id: &str, name: &str) -> NewProposal {
        let after = json!({
            "id": id,
            "username": username,
            "name": name,
            "config": [{"engine": "metrics", "title": "W"}],
            "project_id": "p1",
            "created_at": "2026-01-01T00:00:00.000Z"
        });
        NewProposal {
            kind: "dashboard".to_string(),
            dashboard_id: id.to_string(),
            dashboard_name: name.to_string(),
            project_id: Some("p1".to_string()),
            before_json: None,
            after_json: Some(serde_json::to_string(&after).unwrap()),
            change_summary: "Create".to_string(),
        }
    }

    #[test]
    fn accept_then_revert_restores_state() {
        let (db, dir) = temp_db();
        let conn = db.get_system_conn().unwrap();
        seed_user(&conn, "alice");
        let np = create_board_proposal(&conn, "alice", "d1", "My Board");
        let created = create_proposal(&conn, &np, "chat1").unwrap();
        let pid = created["id"].as_str().unwrap().to_string();

        // Nothing is written before accept.
        assert!(load_dashboard_row(&conn, "d1", "alice").unwrap().is_none());

        let accepted = accept_proposal(&conn, "alice", &pid, 60).unwrap();
        assert_eq!(accepted["status"], "accepted");
        assert_eq!(accepted["rollback_available"], true);
        let live = load_dashboard_row(&conn, "d1", "alice").unwrap().unwrap();
        assert_eq!(live.name, "My Board");

        let reverted = revert_proposal(&conn, "alice", &pid).unwrap();
        assert_eq!(reverted["status"], "reverted");
        assert!(load_dashboard_row(&conn, "d1", "alice").unwrap().is_none());
        drop(conn);
        drop(db);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn reject_leaves_dashboard_untouched_and_requires_pending() {
        let (db, dir) = temp_db();
        let conn = db.get_system_conn().unwrap();
        seed_user(&conn, "alice");
        let np = create_board_proposal(&conn, "alice", "d2", "Board 2");
        let created = create_proposal(&conn, &np, "chat1").unwrap();
        let pid = created["id"].as_str().unwrap().to_string();
        let rejected = reject_proposal(&conn, "alice", &pid).unwrap();
        assert_eq!(rejected["status"], "rejected");
        assert!(load_dashboard_row(&conn, "d2", "alice").unwrap().is_none());
        let err = accept_proposal(&conn, "alice", &pid, 60).unwrap_err();
        assert_eq!(err.status, 409);
        // Other users cannot see or act on it.
        let err = reject_proposal(&conn, "bob", &pid).unwrap_err();
        assert_eq!(err.status, 404);
        drop(conn);
        drop(db);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn revert_fails_after_manual_modification_or_expiry() {
        let (db, dir) = temp_db();
        let conn = db.get_system_conn().unwrap();
        seed_user(&conn, "alice");
        let np = create_board_proposal(&conn, "alice", "d3", "Board 3");
        let created = create_proposal(&conn, &np, "chat1").unwrap();
        let pid = created["id"].as_str().unwrap().to_string();
        accept_proposal(&conn, "alice", &pid, 60).unwrap();

        // Simulate a manual edit after acceptance.
        conn.execute(
            "UPDATE dashboards SET name = 'Renamed' WHERE id = 'd3' AND username = 'alice'",
            [],
        )
        .unwrap();
        let err = revert_proposal(&conn, "alice", &pid).unwrap_err();
        assert_eq!(err.status, 409);
        assert_eq!(load_dashboard_row(&conn, "d3", "alice").unwrap().unwrap().name, "Renamed");
        let stored: String = conn
            .query_row("SELECT status FROM ai_proposals WHERE id = ?1", [&pid], |r| r.get(0))
            .unwrap();
        assert_eq!(stored, "superseded");

        // Expired rollback window.
        let np2 = create_board_proposal(&conn, "alice", "d4", "Board 4");
        let created2 = create_proposal(&conn, &np2, "chat1").unwrap();
        let pid2 = created2["id"].as_str().unwrap().to_string();
        accept_proposal(&conn, "alice", &pid2, 60).unwrap();
        conn.execute(
            "UPDATE ai_proposals SET expires_at = '2020-01-01T00:00:00Z' WHERE id = ?1",
            [&pid2],
        )
        .unwrap();
        let err = revert_proposal(&conn, "alice", &pid2).unwrap_err();
        assert_eq!(err.status, 409);
        assert!(err.message.contains("expired"));
        drop(conn);
        drop(db);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn update_and_delete_roundtrip() {
        let (db, dir) = temp_db();
        let conn = db.get_system_conn().unwrap();
        seed_user(&conn, "alice");
        conn.execute(
            "INSERT INTO dashboards (id, username, name, config, project_id, created_at) VALUES ('d5', 'alice', 'Old', '[]', 'p1', '2025-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        let existing = load_dashboard_row(&conn, "d5", "alice").unwrap().unwrap();
        let after = json!({
            "id": "d5", "username": "alice", "name": "New",
            "config": [{"engine": "metrics", "title": "W2"}],
            "project_id": "p1", "created_at": "2025-01-01T00:00:00Z"
        });
        let np = NewProposal {
            kind: "dashboard".to_string(),
            dashboard_id: "d5".to_string(),
            dashboard_name: "New".to_string(),
            project_id: Some("p1".to_string()),
            before_json: Some(serde_json::to_string(&existing.to_json("alice")).unwrap()),
            after_json: Some(serde_json::to_string(&after).unwrap()),
            change_summary: "Update".to_string(),
        };
        let created = create_proposal(&conn, &np, "chat1").unwrap();
        let pid = created["id"].as_str().unwrap().to_string();
        accept_proposal(&conn, "alice", &pid, 60).unwrap();
        assert_eq!(load_dashboard_row(&conn, "d5", "alice").unwrap().unwrap().name, "New");
        revert_proposal(&conn, "alice", &pid).unwrap();
        assert_eq!(load_dashboard_row(&conn, "d5", "alice").unwrap().unwrap().name, "Old");

        // Delete proposal.
        let existing = load_dashboard_row(&conn, "d5", "alice").unwrap().unwrap();
        let del = NewProposal {
            kind: "dashboard".to_string(),
            dashboard_id: "d5".to_string(),
            dashboard_name: "Old".to_string(),
            project_id: Some("p1".to_string()),
            before_json: Some(serde_json::to_string(&existing.to_json("alice")).unwrap()),
            after_json: None,
            change_summary: "Delete".to_string(),
        };
        let created = create_proposal(&conn, &del, "chat1").unwrap();
        let pid = created["id"].as_str().unwrap().to_string();
        accept_proposal(&conn, "alice", &pid, 60).unwrap();
        assert!(load_dashboard_row(&conn, "d5", "alice").unwrap().is_none());
        revert_proposal(&conn, "alice", &pid).unwrap();
        assert_eq!(load_dashboard_row(&conn, "d5", "alice").unwrap().unwrap().name, "Old");
        drop(conn);
        drop(db);
        let _ = std::fs::remove_dir_all(dir);
    }
}
