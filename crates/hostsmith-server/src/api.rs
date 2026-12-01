//! REST API handlers (`/api/v1`).

use actix_web::http::header;
use actix_web::{web, HttpRequest, HttpResponse};
use hostsmith_core::api::*;
use hostsmith_core::{hosts, platform, Entry, HostsFile};
use serde::Deserialize;
use similar::TextDiff;

use crate::auth::{self, AuthUser};
use crate::error::{ApiError, ApiResult};
use crate::{db, AppState};

type State = web::Data<AppState>;

const BCRYPT_FREE_NAME_MAX: usize = 100;

pub fn configure(cfg: &mut web::ServiceConfig) {
    cfg.app_data(
        web::JsonConfig::default()
            .limit(4 * 1024 * 1024)
            .error_handler(|e, _| ApiError::BadRequest(format!("invalid JSON body: {e}")).into()),
    )
    .app_data(
        web::QueryConfig::default()
            .error_handler(|e, _| ApiError::BadRequest(format!("invalid query: {e}")).into()),
    )
    .app_data(
        web::PathConfig::default()
            .error_handler(|e, _| ApiError::BadRequest(format!("invalid path: {e}")).into()),
    )
    .service(
        web::scope("/api/v1")
            .route("/health", web::get().to(health))
            .route("/auth/login", web::post().to(login))
            .route("/auth/logout", web::post().to(logout))
            .route("/auth/me", web::get().to(me))
            .route("/auth/password", web::post().to(change_password))
            .route("/status", web::get().to(status))
            .route("/entries", web::get().to(list_entries))
            .route("/entries", web::post().to(create_entry))
            .route("/entries/{line}", web::put().to(update_entry))
            .route("/entries/{line}", web::delete().to(delete_entry))
            .route("/entries/{line}/enabled", web::put().to(set_enabled))
            .route("/raw", web::get().to(get_raw))
            .route("/raw", web::put().to(put_raw))
            .route("/export", web::get().to(export))
            .route("/import", web::post().to(import))
            .route("/history", web::get().to(list_history))
            .route("/history/{id}", web::get().to(get_history))
            .route("/history/{id}/diff", web::get().to(history_diff))
            .route("/history/{id}/restore", web::post().to(restore_history))
            .route("/flush-dns", web::post().to(flush_dns))
            .route("/users", web::get().to(list_users))
            .route("/users", web::post().to(create_user))
            .route("/users/{id}", web::patch().to(patch_user))
            .route("/users/{id}", web::delete().to(delete_user))
            .route("/tokens", web::get().to(list_tokens))
            .route("/tokens", web::post().to(create_token))
            .route("/tokens/{id}", web::delete().to(delete_token))
            .default_service(web::to(api_not_found)),
    )
    .configure(crate::web_ui::configure);
}

async fn api_not_found() -> ApiResult<HttpResponse> {
    Err(ApiError::NotFound("unknown API endpoint".into()))
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> ApiResult<T> {
    web::block(f)
        .await
        .map_err(|e| ApiError::Internal(format!("background task failed: {e}")))
}

/// Revision sent by the client in `If-Match`, without quotes.
fn if_match(req: &HttpRequest) -> Option<String> {
    let v = req.headers().get(header::IF_MATCH)?.to_str().ok()?.trim();
    let v = v.strip_prefix("W/").unwrap_or(v).trim_matches('"');
    (!v.is_empty() && v != "*").then(|| v.to_string())
}

fn in_future(secs: i64) -> String {
    (chrono::Utc::now() + chrono::Duration::seconds(secs))
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

// ------------------------------------------------------------------ auth --

async fn health() -> HttpResponse {
    HttpResponse::Ok()
        .json(serde_json::json!({ "status": "ok", "version": env!("CARGO_PKG_VERSION") }))
}

async fn login(
    state: State,
    req: HttpRequest,
    body: web::Json<LoginRequest>,
) -> ApiResult<HttpResponse> {
    let body = body.into_inner();
    let peer = req
        .peer_addr()
        .map(|a| a.ip().to_string())
        .unwrap_or_default();
    let key = format!("{}|{}", body.username.trim().to_lowercase(), peer);
    state.check_login_allowed(&key)?;

    let user = {
        let db = state.db();
        db::user_by_name(&db, body.username.trim())?
    };
    // Always verify against *some* hash so response time does not reveal
    // whether the account exists.
    let hash = user
        .as_ref()
        .map(|u| u.password_hash.clone())
        .unwrap_or_else(|| state.dummy_hash.clone());
    let pw = body.password.clone();
    let ok = blocking(move || auth::verify_password(&hash, &pw)).await?;
    let user = match (ok, user) {
        (true, Some(u)) => u,
        _ => {
            state.record_login_failure(&key);
            tracing::warn!(username = %body.username, %peer, "failed login");
            return Err(ApiError::InvalidCredentials);
        }
    };
    state.clear_login_failures(&key);

    let (token, token_hash) = auth::new_token();
    let named = body
        .token_name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty());
    let (kind, name, expires) = match named {
        Some(n) => (
            "token",
            n.chars().take(BCRYPT_FREE_NAME_MAX).collect::<String>(),
            in_future(90 * 24 * 3600),
        ),
        None => (
            "session",
            "web session".to_string(),
            in_future(state.cfg.session_hours * 3600),
        ),
    };
    {
        let db = state.db();
        db::insert_session(&db, user.id, &token_hash, kind, &name, Some(&expires))?;
    }
    tracing::info!(username = %user.username, kind, "login");

    let mut resp = HttpResponse::Ok();
    let shown_token = if kind == "session" {
        // Web sessions live in an HttpOnly cookie; JavaScript never sees them.
        resp.cookie(auth::session_cookie(
            &token,
            state.cfg.session_hours * 3600,
            state.cfg.secure_cookies,
        ));
        String::new()
    } else {
        token
    };
    Ok(resp.json(LoginResponse {
        token: shown_token,
        expires_at: Some(expires),
        user: user.view(),
    }))
}

async fn logout(state: State, user: AuthUser) -> ApiResult<HttpResponse> {
    db::delete_session(&state.db(), user.session_id)?;
    Ok(HttpResponse::NoContent()
        .cookie(auth::clear_cookie(state.cfg.secure_cookies))
        .finish())
}

async fn me(state: State, user: AuthUser) -> ApiResult<HttpResponse> {
    let row = db::user_by_id(&state.db(), user.id)?.ok_or(ApiError::Unauthorized)?;
    Ok(HttpResponse::Ok().json(row.view()))
}

async fn change_password(
    state: State,
    user: AuthUser,
    body: web::Json<PasswordChange>,
) -> ApiResult<HttpResponse> {
    let body = body.into_inner();
    auth::validate_password(&body.new_password)?;
    let row = db::user_by_id(&state.db(), user.id)?.ok_or(ApiError::Unauthorized)?;
    let current = body.current_password.clone();
    let hash = row.password_hash.clone();
    if !blocking(move || auth::verify_password(&hash, &current)).await? {
        return Err(ApiError::Forbidden("current password is incorrect".into()));
    }
    let new = body.new_password.clone();
    let new_hash = blocking(move || auth::hash_password(&new))
        .await?
        .map_err(ApiError::Internal)?;
    let db = state.db();
    db::set_password(&db, user.id, &new_hash)?;
    db::delete_user_sessions_except(&db, user.id, user.session_id)?;
    Ok(HttpResponse::NoContent().finish())
}

// ---------------------------------------------------------------- status --

async fn status(state: State, _user: AuthUser) -> ApiResult<HttpResponse> {
    let content = state.read_hosts()?;
    Ok(HttpResponse::Ok().json(StatusResponse {
        version: env!("CARGO_PKG_VERSION").to_string(),
        hosts_path: state.cfg.hosts_path.display().to_string(),
        os: platform::os_name().to_string(),
        writable: platform::is_writable(&state.cfg.hosts_path),
        entries: HostsFile::parse(&content).entry_count(),
        revision: hosts::revision(&content),
    }))
}

// --------------------------------------------------------------- entries --

#[derive(Deserialize)]
struct ListQuery {
    q: Option<String>,
    enabled: Option<bool>,
}

async fn list_entries(
    state: State,
    _user: AuthUser,
    query: web::Query<ListQuery>,
) -> ApiResult<HttpResponse> {
    let content = state.read_hosts()?;
    let file = HostsFile::parse(&content);
    let needle = query
        .q
        .as_deref()
        .map(str::to_lowercase)
        .filter(|q| !q.is_empty());
    let entries = file
        .entries()
        .into_iter()
        .filter(|e| query.enabled.is_none_or(|en| e.enabled == en))
        .filter(|e| match &needle {
            None => true,
            Some(n) => {
                e.ip.to_lowercase().contains(n)
                    || e.hostnames.iter().any(|h| h.to_lowercase().contains(n))
                    || e.comment
                        .as_deref()
                        .is_some_and(|c| c.to_lowercase().contains(n))
            }
        })
        .collect();
    Ok(HttpResponse::Ok().json(EntriesResponse {
        revision: hosts::revision(&content),
        path: state.cfg.hosts_path.display().to_string(),
        entries,
        conflicts: file.conflicts(),
    }))
}

fn change_response(applied: crate::Applied<EntryView>) -> ChangeResponse {
    ChangeResponse {
        revision: applied.revision,
        entry: Some(applied.value),
        history_id: applied.history_id,
    }
}

async fn create_entry(
    state: State,
    user: AuthUser,
    req: HttpRequest,
    body: web::Json<EntryInput>,
) -> ApiResult<HttpResponse> {
    user.require(Role::Editor)?;
    let b = body.into_inner();
    let entry = Entry::new(&b.ip, &b.hostnames, b.comment.as_deref(), b.enabled)?;
    let summary = format!("added {} -> {}", entry.hostnames.join(", "), entry.ip);
    let applied = state.apply(&user.username, "add", if_match(&req).as_deref(), |cur| {
        let mut f = HostsFile::parse(cur);
        let line = f.add(entry);
        let view = f.entry(line).expect("entry was just added");
        Ok((f.render(), summary, view))
    })?;
    Ok(HttpResponse::Created().json(change_response(applied)))
}

async fn update_entry(
    state: State,
    user: AuthUser,
    req: HttpRequest,
    path: web::Path<usize>,
    body: web::Json<EntryInput>,
) -> ApiResult<HttpResponse> {
    user.require(Role::Editor)?;
    let line = path.into_inner();
    let b = body.into_inner();
    let entry = Entry::new(&b.ip, &b.hostnames, b.comment.as_deref(), b.enabled)?;
    let summary = format!("updated {} -> {}", entry.hostnames.join(", "), entry.ip);
    let applied = state.apply(&user.username, "update", if_match(&req).as_deref(), |cur| {
        let mut f = HostsFile::parse(cur);
        f.update(line, entry)?;
        let view = f.entry(line).expect("entry was just updated");
        Ok((f.render(), summary, view))
    })?;
    Ok(HttpResponse::Ok().json(change_response(applied)))
}

async fn set_enabled(
    state: State,
    user: AuthUser,
    req: HttpRequest,
    path: web::Path<usize>,
    body: web::Json<EnabledInput>,
) -> ApiResult<HttpResponse> {
    user.require(Role::Editor)?;
    let line = path.into_inner();
    let enabled = body.enabled;
    let applied = state.apply(&user.username, "toggle", if_match(&req).as_deref(), |cur| {
        let mut f = HostsFile::parse(cur);
        let view = f.set_enabled(line, enabled)?;
        let summary = format!(
            "{} {}",
            if enabled { "enabled" } else { "disabled" },
            view.hostnames.join(", ")
        );
        Ok((f.render(), summary, view))
    })?;
    Ok(HttpResponse::Ok().json(change_response(applied)))
}

async fn delete_entry(
    state: State,
    user: AuthUser,
    req: HttpRequest,
    path: web::Path<usize>,
) -> ApiResult<HttpResponse> {
    user.require(Role::Editor)?;
    let line = path.into_inner();
    let applied = state.apply(&user.username, "delete", if_match(&req).as_deref(), |cur| {
        let mut f = HostsFile::parse(cur);
        let view = f.delete(line)?;
        let summary = format!("removed {} ({})", view.hostnames.join(", "), view.ip);
        Ok((f.render(), summary, view))
    })?;
    Ok(HttpResponse::Ok().json(change_response(applied)))
}

// ------------------------------------------------------- raw / import ----

async fn get_raw(state: State, _user: AuthUser) -> ApiResult<HttpResponse> {
    let content = state.read_hosts()?;
    Ok(HttpResponse::Ok().json(RawResponse {
        revision: hosts::revision(&content),
        content,
    }))
}

/// Re-render `content` using the line ending style of the file currently on
/// disk (browsers always submit `\n`).
fn normalize_like(current: &str, content: &str) -> String {
    let mut new = HostsFile::parse(content);
    new.set_crlf(HostsFile::parse(current).is_crlf());
    new.render()
}

async fn put_raw(
    state: State,
    user: AuthUser,
    req: HttpRequest,
    body: web::Json<RawUpdate>,
) -> ApiResult<HttpResponse> {
    user.require(Role::Editor)?;
    let content = body.into_inner().content;
    if content.contains('\0') {
        return Err(ApiError::BadRequest(
            "content must not contain NUL bytes".into(),
        ));
    }
    let applied = state.apply(
        &user.username,
        "raw-edit",
        if_match(&req).as_deref(),
        |cur| {
            Ok((
                normalize_like(cur, &content),
                "edited raw file".to_string(),
                (),
            ))
        },
    )?;
    Ok(HttpResponse::Ok().json(ChangeResponse {
        revision: applied.revision,
        entry: None,
        history_id: applied.history_id,
    }))
}

async fn export(state: State, _user: AuthUser) -> ApiResult<HttpResponse> {
    let content = state.read_hosts()?;
    Ok(HttpResponse::Ok()
        .content_type("text/plain; charset=utf-8")
        .insert_header((
            header::CONTENT_DISPOSITION,
            "attachment; filename=\"hosts\"",
        ))
        .body(content))
}

async fn import(
    state: State,
    user: AuthUser,
    req: HttpRequest,
    body: web::Json<ImportRequest>,
) -> ApiResult<HttpResponse> {
    user.require(Role::Editor)?;
    let b = body.into_inner();
    if b.content.contains('\0') {
        return Err(ApiError::BadRequest(
            "content must not contain NUL bytes".into(),
        ));
    }
    let applied = state.apply(
        &user.username,
        "import",
        if_match(&req).as_deref(),
        |cur| match b.mode {
            ImportMode::Replace => {
                let n = HostsFile::parse(&b.content).entry_count();
                Ok((
                    normalize_like(cur, &b.content),
                    format!("imported file ({n} entries, replace)"),
                    n,
                ))
            }
            ImportMode::Merge => {
                let mut f = HostsFile::parse(cur);
                let added = f.merge(&HostsFile::parse(&b.content));
                Ok((
                    f.render(),
                    format!("imported {added} new entries (merge)"),
                    added,
                ))
            }
        },
    )?;
    Ok(HttpResponse::Ok().json(ImportResponse {
        revision: applied.revision,
        added: applied.value,
        history_id: applied.history_id,
    }))
}

// --------------------------------------------------------------- history --

#[derive(Deserialize)]
struct HistoryQuery {
    limit: Option<i64>,
    offset: Option<i64>,
}

async fn list_history(
    state: State,
    _user: AuthUser,
    q: web::Query<HistoryQuery>,
) -> ApiResult<HttpResponse> {
    state.sync_history()?;
    let limit = q.limit.unwrap_or(50).clamp(1, 500);
    let offset = q.offset.unwrap_or(0).max(0);
    let items = db::list_history(&state.db(), limit, offset)?;
    Ok(HttpResponse::Ok().json(items))
}

async fn get_history(
    state: State,
    _user: AuthUser,
    path: web::Path<i64>,
) -> ApiResult<HttpResponse> {
    let id = path.into_inner();
    let (item, content) = db::get_history(&state.db(), id)?
        .ok_or_else(|| ApiError::NotFound(format!("no history entry #{id}")))?;
    Ok(HttpResponse::Ok().json(HistoryDetail { item, content }))
}

#[derive(Deserialize)]
struct DiffQuery {
    /// `previous` (default), `current` or a history id.
    against: Option<String>,
}

async fn history_diff(
    state: State,
    _user: AuthUser,
    path: web::Path<i64>,
    q: web::Query<DiffQuery>,
) -> ApiResult<HttpResponse> {
    let id = path.into_inner();
    let (_, to_content) = db::get_history(&state.db(), id)?
        .ok_or_else(|| ApiError::NotFound(format!("no history entry #{id}")))?;

    let (from_label, from_content) = match q.against.as_deref().unwrap_or("previous") {
        "previous" => {
            let prev = db::previous_content(&state.db(), id)?;
            match prev {
                Some((pid, c)) => (format!("history #{pid}"), c),
                None => ("empty".to_string(), String::new()),
            }
        }
        "current" => ("current file".to_string(), state.read_hosts()?),
        other => {
            let nid: i64 = other.parse().map_err(|_| {
                ApiError::BadRequest("`against` must be previous, current or an id".into())
            })?;
            let found = db::get_history(&state.db(), nid)?
                .ok_or_else(|| ApiError::NotFound(format!("no history entry #{nid}")))?;
            (format!("history #{nid}"), found.1)
        }
    };
    let to_label = format!("history #{id}");
    let diff = TextDiff::from_lines(&from_content, &to_content)
        .unified_diff()
        .context_radius(3)
        .header(&from_label, &to_label)
        .to_string();
    Ok(HttpResponse::Ok().json(DiffResponse {
        from: from_label,
        to: to_label,
        diff,
    }))
}

async fn restore_history(
    state: State,
    user: AuthUser,
    path: web::Path<i64>,
) -> ApiResult<HttpResponse> {
    user.require(Role::Editor)?;
    let id = path.into_inner();
    let (_, content) = db::get_history(&state.db(), id)?
        .ok_or_else(|| ApiError::NotFound(format!("no history entry #{id}")))?;
    let applied = state.apply(&user.username, "restore", None, |_| {
        Ok((content, format!("restored snapshot #{id}"), ()))
    })?;
    Ok(HttpResponse::Ok().json(ChangeResponse {
        revision: applied.revision,
        entry: None,
        history_id: applied.history_id,
    }))
}

async fn flush_dns(user: AuthUser) -> ApiResult<HttpResponse> {
    user.require(Role::Editor)?;
    let result = blocking(platform::flush_dns).await?;
    Ok(HttpResponse::Ok().json(match result {
        Ok(message) => FlushResponse { ok: true, message },
        Err(message) => FlushResponse { ok: false, message },
    }))
}

// ----------------------------------------------------------------- users --

async fn list_users(state: State, user: AuthUser) -> ApiResult<HttpResponse> {
    user.require(Role::Admin)?;
    let users: Vec<UserView> = db::list_users(&state.db())?
        .iter()
        .map(|u| u.view())
        .collect();
    Ok(HttpResponse::Ok().json(users))
}

async fn create_user(
    state: State,
    user: AuthUser,
    body: web::Json<NewUser>,
) -> ApiResult<HttpResponse> {
    user.require(Role::Admin)?;
    let b = body.into_inner();
    let username = b.username.trim().to_string();
    auth::validate_username(&username)?;
    auth::validate_password(&b.password)?;
    if db::user_by_name(&state.db(), &username)?.is_some() {
        return Err(ApiError::Conflict(format!(
            "user `{username}` already exists"
        )));
    }
    let pw = b.password.clone();
    let hash = blocking(move || auth::hash_password(&pw))
        .await?
        .map_err(ApiError::Internal)?;
    let db = state.db();
    let id = db::create_user(&db, &username, &hash, b.role)?;
    let created =
        db::user_by_id(&db, id)?.ok_or_else(|| ApiError::Internal("user vanished".into()))?;
    tracing::info!(by = %user.username, new_user = %username, role = %b.role, "user created");
    Ok(HttpResponse::Created().json(created.view()))
}

async fn patch_user(
    state: State,
    user: AuthUser,
    path: web::Path<i64>,
    body: web::Json<UserPatch>,
) -> ApiResult<HttpResponse> {
    user.require(Role::Admin)?;
    let id = path.into_inner();
    let patch = body.into_inner();
    let target = db::user_by_id(&state.db(), id)?
        .ok_or_else(|| ApiError::NotFound(format!("no user with id {id}")))?;

    if let Some(role) = patch.role {
        if target.role == Role::Admin && role != Role::Admin && db::count_admins(&state.db())? <= 1
        {
            return Err(ApiError::Conflict(
                "cannot demote the last administrator".into(),
            ));
        }
    }
    let new_hash = match patch.password {
        Some(pw) => {
            auth::validate_password(&pw)?;
            Some(
                blocking(move || auth::hash_password(&pw))
                    .await?
                    .map_err(ApiError::Internal)?,
            )
        }
        None => None,
    };
    let db = state.db();
    if let Some(role) = patch.role {
        db::set_role(&db, id, role)?;
    }
    if let Some(h) = new_hash {
        db::set_password(&db, id, &h)?;
        db::delete_all_user_sessions(&db, id)?;
    }
    let updated =
        db::user_by_id(&db, id)?.ok_or_else(|| ApiError::Internal("user vanished".into()))?;
    Ok(HttpResponse::Ok().json(updated.view()))
}

async fn delete_user(
    state: State,
    user: AuthUser,
    path: web::Path<i64>,
) -> ApiResult<HttpResponse> {
    user.require(Role::Admin)?;
    let id = path.into_inner();
    if id == user.id {
        return Err(ApiError::Conflict(
            "you cannot delete your own account".into(),
        ));
    }
    let db = state.db();
    let target = db::user_by_id(&db, id)?
        .ok_or_else(|| ApiError::NotFound(format!("no user with id {id}")))?;
    if target.role == Role::Admin && db::count_admins(&db)? <= 1 {
        return Err(ApiError::Conflict(
            "cannot delete the last administrator".into(),
        ));
    }
    db::delete_user(&db, id)?;
    Ok(HttpResponse::NoContent().finish())
}

// ---------------------------------------------------------------- tokens --

async fn list_tokens(state: State, user: AuthUser) -> ApiResult<HttpResponse> {
    Ok(HttpResponse::Ok().json(db::list_tokens(&state.db(), user.id)?))
}

async fn create_token(
    state: State,
    user: AuthUser,
    body: web::Json<NewToken>,
) -> ApiResult<HttpResponse> {
    let b = body.into_inner();
    let name = b.name.trim();
    if name.is_empty() || name.chars().count() > BCRYPT_FREE_NAME_MAX {
        return Err(ApiError::BadRequest(
            "token name must be 1-100 characters".into(),
        ));
    }
    let (token, hash) = auth::new_token();
    let expires = b.expires_in_days.map(|d| in_future(d as i64 * 24 * 3600));
    let db = state.db();
    let id = db::insert_session(&db, user.id, &hash, "token", name, expires.as_deref())?;
    let info = db::token_view(&db, id)?;
    Ok(HttpResponse::Created().json(NewTokenResponse { token, info }))
}

async fn delete_token(
    state: State,
    user: AuthUser,
    path: web::Path<i64>,
) -> ApiResult<HttpResponse> {
    let id = path.into_inner();
    if db::delete_token(&state.db(), user.id, id)? {
        Ok(HttpResponse::NoContent().finish())
    } else {
        Err(ApiError::NotFound(format!("no token with id {id}")))
    }
}
