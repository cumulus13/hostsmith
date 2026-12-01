//! Hostsmith server: a web UI and REST API for managing the hosts file.

pub mod api;
pub mod auth;
pub mod db;
pub mod error;
pub mod web_ui;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use hostsmith_core::api::Role;
use hostsmith_core::{hosts, platform};
use rusqlite::Connection;

use crate::error::{ApiError, ApiResult};

#[derive(Debug, Clone)]
pub struct Config {
    pub hosts_path: PathBuf,
    pub db_path: PathBuf,
    pub session_hours: i64,
    pub secure_cookies: bool,
    pub max_history: usize,
}

pub struct AppState {
    pub cfg: Config,
    db: Mutex<Connection>,
    file_lock: Mutex<()>,
    limiter: Mutex<HashMap<String, (u32, Instant)>>,
    pub dummy_hash: String,
}

/// Result of a successful modification of the hosts file.
pub struct Applied<T> {
    pub revision: String,
    pub history_id: Option<i64>,
    pub value: T,
}

const MAX_FAILURES: u32 = 5;
const FAILURE_WINDOW: Duration = Duration::from_secs(10 * 60);

impl AppState {
    pub fn new(cfg: Config) -> anyhow::Result<AppState> {
        if let Some(parent) = cfg.db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = db::open(&cfg.db_path)?;
        db::purge_expired(&conn)?;
        let dummy_hash =
            auth::hash_password("hostsmith-dummy-password").map_err(anyhow::Error::msg)?;
        Ok(AppState {
            cfg,
            db: Mutex::new(conn),
            file_lock: Mutex::new(()),
            limiter: Mutex::new(HashMap::new()),
            dummy_hash,
        })
    }

    pub fn db(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn read_hosts(&self) -> ApiResult<String> {
        platform::read_hosts(&self.cfg.hosts_path).map_err(|e| {
            ApiError::Internal(format!(
                "cannot read {}: {e}",
                self.cfg.hosts_path.display()
            ))
        })
    }

    /// Make sure the history knows about the current content of the hosts file
    /// (initial baseline, or changes made outside of Hostsmith).
    pub fn sync_history(&self) -> ApiResult<()> {
        let _g = self.file_lock.lock().unwrap_or_else(|e| e.into_inner());
        let content = self.read_hosts()?;
        self.record_external(&content)
    }

    fn record_external(&self, content: &str) -> ApiResult<()> {
        let rev = hosts::revision(content);
        let db = self.db();
        match db::latest_revision(&db)? {
            None => {
                db::insert_history(&db, "system", "baseline", "initial snapshot", content, &rev)?;
            }
            Some(last) if last != rev => {
                db::insert_history(
                    &db,
                    "system",
                    "external",
                    "hosts file changed outside Hostsmith",
                    content,
                    &rev,
                )?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Apply a change to the hosts file.
    ///
    /// `f` receives the current content and returns
    /// `(new_content, summary, value)`. The file is written in place and a
    /// history snapshot is recorded. `expected` is the revision the client
    /// based its change on (optimistic concurrency).
    pub fn apply<T>(
        &self,
        actor: &str,
        action: &str,
        expected: Option<&str>,
        f: impl FnOnce(&str) -> ApiResult<(String, String, T)>,
    ) -> ApiResult<Applied<T>> {
        let _g = self.file_lock.lock().unwrap_or_else(|e| e.into_inner());
        let current = self.read_hosts()?;
        let cur_rev = hosts::revision(&current);
        self.record_external(&current)?;

        if let Some(exp) = expected {
            if exp != cur_rev {
                return Err(ApiError::Conflict(
                    "the hosts file changed since it was loaded - reload and try again".into(),
                ));
            }
        }

        let (new_content, summary, value) = f(&current)?;
        if new_content == current {
            return Ok(Applied {
                revision: cur_rev,
                history_id: None,
                value,
            });
        }

        platform::write_hosts(&self.cfg.hosts_path, &new_content)?;
        let new_rev = hosts::revision(&new_content);
        let id = {
            let db = self.db();
            let id = db::insert_history(&db, actor, action, &summary, &new_content, &new_rev)?;
            db::prune_history(&db, self.cfg.max_history)?;
            id
        };
        tracing::info!(actor, action, %summary, "hosts file updated");
        Ok(Applied {
            revision: new_rev,
            history_id: Some(id),
            value,
        })
    }

    // ------------------------------------------------- login throttling --

    pub fn check_login_allowed(&self, key: &str) -> ApiResult<()> {
        let mut map = self.limiter.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((count, since)) = map.get(key).copied() {
            if since.elapsed() > FAILURE_WINDOW {
                map.remove(key);
            } else if count >= MAX_FAILURES {
                return Err(ApiError::TooManyRequests(
                    "too many failed login attempts - try again in a few minutes".into(),
                ));
            }
        }
        Ok(())
    }

    pub fn record_login_failure(&self, key: &str) {
        let mut map = self.limiter.lock().unwrap_or_else(|e| e.into_inner());
        let e = map.entry(key.to_string()).or_insert((0, Instant::now()));
        e.0 += 1;
    }

    pub fn clear_login_failures(&self, key: &str) {
        self.limiter
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(key);
    }
}

/// Create the first administrator when the user table is empty.
///
/// Returns `Some((username, generated_password))` when an account was
/// created; `generated_password` is `None` when the password was supplied by
/// the operator (and therefore must not be echoed).
pub fn bootstrap_admin(
    state: &AppState,
    password_from_env: Option<String>,
) -> anyhow::Result<Option<(String, Option<String>)>> {
    let db = state.db();
    if db::count_users(&db)? > 0 {
        return Ok(None);
    }
    let supplied = password_from_env.filter(|p| auth::validate_password(p).is_ok());
    let generated = supplied.is_none().then(|| auth::random_password(20));
    let password = supplied
        .or_else(|| generated.clone())
        .expect("a password exists");
    let hash = auth::hash_password(&password).map_err(anyhow::Error::msg)?;
    db::create_user(&db, "admin", &hash, Role::Admin)?;
    Ok(Some(("admin".to_string(), generated)))
}

pub use api::configure;
