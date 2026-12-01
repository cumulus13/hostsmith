//! SQLite persistence: users, sessions/API tokens and the change history.

use std::path::Path;

use chrono::{SecondsFormat, Utc};
use hostsmith_core::api::{HistoryItem, Role, TokenView, UserView};
use rusqlite::{params, Connection, OptionalExtension, Row};

pub fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

pub fn open(path: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA journal_mode = WAL;
         PRAGMA busy_timeout = 5000;
         CREATE TABLE IF NOT EXISTS users (
             id            INTEGER PRIMARY KEY,
             username      TEXT NOT NULL UNIQUE COLLATE NOCASE,
             password_hash TEXT NOT NULL,
             role          TEXT NOT NULL,
             created_at    TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS sessions (
             id           INTEGER PRIMARY KEY,
             user_id      INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
             token_hash   TEXT NOT NULL UNIQUE,
             kind         TEXT NOT NULL,
             name         TEXT NOT NULL,
             created_at   TEXT NOT NULL,
             expires_at   TEXT,
             last_used_at TEXT
         );
         CREATE TABLE IF NOT EXISTS history (
             id         INTEGER PRIMARY KEY,
             created_at TEXT NOT NULL,
             actor      TEXT NOT NULL,
             action     TEXT NOT NULL,
             summary    TEXT NOT NULL,
             revision   TEXT NOT NULL,
             content    TEXT NOT NULL
         );",
    )?;
    Ok(conn)
}

// ---------------------------------------------------------------- users --

#[derive(Debug, Clone)]
pub struct UserRow {
    pub id: i64,
    pub username: String,
    pub password_hash: String,
    pub role: Role,
    pub created_at: String,
}

impl UserRow {
    pub fn view(&self) -> UserView {
        UserView {
            id: self.id,
            username: self.username.clone(),
            role: self.role,
            created_at: self.created_at.clone(),
        }
    }
}

fn user_from_row(r: &Row<'_>) -> rusqlite::Result<UserRow> {
    let role: String = r.get(3)?;
    Ok(UserRow {
        id: r.get(0)?,
        username: r.get(1)?,
        password_hash: r.get(2)?,
        role: Role::parse(&role).unwrap_or(Role::Viewer),
        created_at: r.get(4)?,
    })
}

const USER_COLS: &str = "id, username, password_hash, role, created_at";

pub fn create_user(
    c: &Connection,
    username: &str,
    hash: &str,
    role: Role,
) -> rusqlite::Result<i64> {
    c.execute(
        "INSERT INTO users (username, password_hash, role, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![username, hash, role.as_str(), now()],
    )?;
    Ok(c.last_insert_rowid())
}

pub fn user_by_name(c: &Connection, username: &str) -> rusqlite::Result<Option<UserRow>> {
    c.query_row(
        &format!("SELECT {USER_COLS} FROM users WHERE username = ?1"),
        params![username],
        user_from_row,
    )
    .optional()
}

pub fn user_by_id(c: &Connection, id: i64) -> rusqlite::Result<Option<UserRow>> {
    c.query_row(
        &format!("SELECT {USER_COLS} FROM users WHERE id = ?1"),
        params![id],
        user_from_row,
    )
    .optional()
}

pub fn list_users(c: &Connection) -> rusqlite::Result<Vec<UserRow>> {
    let mut st = c.prepare(&format!("SELECT {USER_COLS} FROM users ORDER BY username"))?;
    let rows = st.query_map([], user_from_row)?;
    rows.collect()
}

pub fn count_users(c: &Connection) -> rusqlite::Result<i64> {
    c.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))
}

pub fn count_admins(c: &Connection) -> rusqlite::Result<i64> {
    c.query_row("SELECT COUNT(*) FROM users WHERE role = 'admin'", [], |r| {
        r.get(0)
    })
}

pub fn delete_user(c: &Connection, id: i64) -> rusqlite::Result<bool> {
    Ok(c.execute("DELETE FROM users WHERE id = ?1", params![id])? > 0)
}

pub fn set_role(c: &Connection, id: i64, role: Role) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE users SET role = ?1 WHERE id = ?2",
        params![role.as_str(), id],
    )?;
    Ok(())
}

pub fn set_password(c: &Connection, id: i64, hash: &str) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE users SET password_hash = ?1 WHERE id = ?2",
        params![hash, id],
    )?;
    Ok(())
}

// ------------------------------------------------------------- sessions --

pub struct SessionUser {
    pub session_id: i64,
    pub user: UserRow,
}

pub fn insert_session(
    c: &Connection,
    user_id: i64,
    token_hash: &str,
    kind: &str,
    name: &str,
    expires_at: Option<&str>,
) -> rusqlite::Result<i64> {
    c.execute(
        "INSERT INTO sessions (user_id, token_hash, kind, name, created_at, expires_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![user_id, token_hash, kind, name, now(), expires_at],
    )?;
    Ok(c.last_insert_rowid())
}

pub fn find_session(c: &Connection, token_hash: &str) -> rusqlite::Result<Option<SessionUser>> {
    let found = c
        .query_row(
            "SELECT s.id, u.id, u.username, u.password_hash, u.role, u.created_at
             FROM sessions s JOIN users u ON u.id = s.user_id
             WHERE s.token_hash = ?1 AND (s.expires_at IS NULL OR s.expires_at > ?2)",
            params![token_hash, now()],
            |r| {
                let role: String = r.get(4)?;
                Ok(SessionUser {
                    session_id: r.get(0)?,
                    user: UserRow {
                        id: r.get(1)?,
                        username: r.get(2)?,
                        password_hash: r.get(3)?,
                        role: Role::parse(&role).unwrap_or(Role::Viewer),
                        created_at: r.get(5)?,
                    },
                })
            },
        )
        .optional()?;
    if let Some(s) = &found {
        c.execute(
            "UPDATE sessions SET last_used_at = ?1 WHERE id = ?2",
            params![now(), s.session_id],
        )?;
    }
    Ok(found)
}

pub fn delete_session(c: &Connection, id: i64) -> rusqlite::Result<()> {
    c.execute("DELETE FROM sessions WHERE id = ?1", params![id])?;
    Ok(())
}

pub fn delete_user_sessions_except(
    c: &Connection,
    user_id: i64,
    keep: i64,
) -> rusqlite::Result<()> {
    c.execute(
        "DELETE FROM sessions WHERE user_id = ?1 AND id <> ?2",
        params![user_id, keep],
    )?;
    Ok(())
}

pub fn delete_all_user_sessions(c: &Connection, user_id: i64) -> rusqlite::Result<()> {
    c.execute("DELETE FROM sessions WHERE user_id = ?1", params![user_id])?;
    Ok(())
}

pub fn purge_expired(c: &Connection) -> rusqlite::Result<()> {
    c.execute(
        "DELETE FROM sessions WHERE expires_at IS NOT NULL AND expires_at <= ?1",
        params![now()],
    )?;
    Ok(())
}

pub fn list_tokens(c: &Connection, user_id: i64) -> rusqlite::Result<Vec<TokenView>> {
    let mut st = c.prepare(
        "SELECT id, name, kind, created_at, expires_at, last_used_at
         FROM sessions WHERE user_id = ?1 ORDER BY id DESC",
    )?;
    let rows = st.query_map(params![user_id], |r| {
        Ok(TokenView {
            id: r.get(0)?,
            name: r.get(1)?,
            kind: r.get(2)?,
            created_at: r.get(3)?,
            expires_at: r.get(4)?,
            last_used_at: r.get(5)?,
        })
    })?;
    rows.collect()
}

pub fn token_view(c: &Connection, id: i64) -> rusqlite::Result<TokenView> {
    c.query_row(
        "SELECT id, name, kind, created_at, expires_at, last_used_at FROM sessions WHERE id = ?1",
        params![id],
        |r| {
            Ok(TokenView {
                id: r.get(0)?,
                name: r.get(1)?,
                kind: r.get(2)?,
                created_at: r.get(3)?,
                expires_at: r.get(4)?,
                last_used_at: r.get(5)?,
            })
        },
    )
}

pub fn delete_token(c: &Connection, user_id: i64, id: i64) -> rusqlite::Result<bool> {
    Ok(c.execute(
        "DELETE FROM sessions WHERE id = ?1 AND user_id = ?2",
        params![id, user_id],
    )? > 0)
}

// -------------------------------------------------------------- history --

fn history_from_row(r: &Row<'_>) -> rusqlite::Result<HistoryItem> {
    Ok(HistoryItem {
        id: r.get(0)?,
        created_at: r.get(1)?,
        actor: r.get(2)?,
        action: r.get(3)?,
        summary: r.get(4)?,
        size: r.get::<_, i64>(5)? as usize,
    })
}

const HIST_COLS: &str = "id, created_at, actor, action, summary, length(CAST(content AS BLOB))";

pub fn insert_history(
    c: &Connection,
    actor: &str,
    action: &str,
    summary: &str,
    content: &str,
    revision: &str,
) -> rusqlite::Result<i64> {
    c.execute(
        "INSERT INTO history (created_at, actor, action, summary, revision, content)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![now(), actor, action, summary, revision, content],
    )?;
    Ok(c.last_insert_rowid())
}

pub fn latest_revision(c: &Connection) -> rusqlite::Result<Option<String>> {
    c.query_row(
        "SELECT revision FROM history ORDER BY id DESC LIMIT 1",
        [],
        |r| r.get(0),
    )
    .optional()
}

pub fn list_history(c: &Connection, limit: i64, offset: i64) -> rusqlite::Result<Vec<HistoryItem>> {
    let mut st = c.prepare(&format!(
        "SELECT {HIST_COLS} FROM history ORDER BY id DESC LIMIT ?1 OFFSET ?2"
    ))?;
    let rows = st.query_map(params![limit, offset], history_from_row)?;
    rows.collect()
}

pub fn get_history(c: &Connection, id: i64) -> rusqlite::Result<Option<(HistoryItem, String)>> {
    c.query_row(
        &format!("SELECT {HIST_COLS}, content FROM history WHERE id = ?1"),
        params![id],
        |r| Ok((history_from_row(r)?, r.get::<_, String>(6)?)),
    )
    .optional()
}

/// Content of the snapshot that precedes `id`, if any.
pub fn previous_content(c: &Connection, id: i64) -> rusqlite::Result<Option<(i64, String)>> {
    c.query_row(
        "SELECT id, content FROM history WHERE id < ?1 ORDER BY id DESC LIMIT 1",
        params![id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
}

pub fn prune_history(c: &Connection, keep: usize) -> rusqlite::Result<()> {
    c.execute(
        "DELETE FROM history WHERE id NOT IN (SELECT id FROM history ORDER BY id DESC LIMIT ?1)",
        params![keep as i64],
    )?;
    Ok(())
}
