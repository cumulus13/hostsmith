//! Password hashing, token generation and the request authentication extractor.

use std::future::{ready, Ready};

use actix_web::cookie::{time::Duration as CookieDuration, Cookie, SameSite};
use actix_web::dev::Payload;
use actix_web::http::{header, Method};
use actix_web::{web, FromRequest, HttpRequest};
use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use argon2::Argon2;
use hostsmith_core::api::Role;
use sha2::{Digest, Sha256};

use crate::db;
use crate::error::ApiError;
use crate::AppState;

pub const COOKIE_NAME: &str = "hostsmith_session";
/// State changing requests authenticated by cookie must carry this header
/// (a custom header cannot be sent cross-site without a CORS preflight).
pub const CSRF_HEADER: &str = "x-requested-with";
pub const CSRF_VALUE: &str = "hostsmith";

pub fn hash_password(password: &str) -> Result<String, String> {
    Argon2::default()
        .hash_password(password.as_bytes())
        .map(|h| h.to_string())
        .map_err(|e| format!("password hashing failed: {e}"))
}

pub fn verify_password(hash: &str, password: &str) -> bool {
    match PasswordHash::new(hash) {
        Ok(parsed) => Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok(),
        Err(_) => false,
    }
}

pub fn validate_username(name: &str) -> Result<(), ApiError> {
    let ok = !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '@'));
    if ok {
        Ok(())
    } else {
        Err(ApiError::BadRequest(
            "username must be 1-64 characters: letters, digits, . _ - @".into(),
        ))
    }
}

pub fn validate_password(pw: &str) -> Result<(), ApiError> {
    if pw.chars().count() < 8 {
        return Err(ApiError::BadRequest(
            "password must be at least 8 characters".into(),
        ));
    }
    if pw.len() > 256 {
        return Err(ApiError::BadRequest("password is too long".into()));
    }
    Ok(())
}

pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut buf = [0u8; N];
    getrandom::fill(&mut buf).expect("operating system random number generator failed");
    buf
}

/// Returns `(token, sha256(token))`. Only the hash is stored.
pub fn new_token() -> (String, String) {
    let token = format!("hsm_{}", hex::encode(random_bytes::<32>()));
    let hash = hash_token(&token);
    (token, hash)
}

pub fn hash_token(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

pub fn random_password(len: usize) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
    let mut out = String::with_capacity(len);
    while out.len() < len {
        for b in random_bytes::<32>() {
            // reject values that would bias the distribution
            if (b as usize) < 256 - 256 % ALPHABET.len() && out.len() < len {
                out.push(ALPHABET[b as usize % ALPHABET.len()] as char);
            }
        }
    }
    out
}

pub fn session_cookie(token: &str, max_age_secs: i64, secure: bool) -> Cookie<'static> {
    Cookie::build(COOKIE_NAME, token.to_string())
        .path("/")
        .http_only(true)
        .same_site(SameSite::Strict)
        .secure(secure)
        .max_age(CookieDuration::seconds(max_age_secs))
        .finish()
}

pub fn clear_cookie(secure: bool) -> Cookie<'static> {
    session_cookie("", 0, secure)
}

/// The authenticated caller.
#[derive(Debug, Clone)]
pub struct AuthUser {
    pub id: i64,
    pub username: String,
    pub role: Role,
    pub session_id: i64,
    pub via_cookie: bool,
}

impl AuthUser {
    pub fn require(&self, needed: Role) -> Result<(), ApiError> {
        if self.role.can(needed) {
            Ok(())
        } else {
            Err(ApiError::Forbidden(format!(
                "this action requires the {needed} role"
            )))
        }
    }
}

fn authenticate(req: &HttpRequest) -> Result<AuthUser, ApiError> {
    let state = req
        .app_data::<web::Data<AppState>>()
        .ok_or_else(|| ApiError::Internal("application state missing".into()))?;

    let (token, via_cookie) = if let Some(h) = req.headers().get(header::AUTHORIZATION) {
        let h = h.to_str().map_err(|_| ApiError::Unauthorized)?;
        let t = h.strip_prefix("Bearer ").ok_or(ApiError::Unauthorized)?;
        (t.trim().to_string(), false)
    } else if let Some(c) = req.cookie(COOKIE_NAME) {
        (c.value().to_string(), true)
    } else {
        return Err(ApiError::Unauthorized);
    };
    if token.is_empty() {
        return Err(ApiError::Unauthorized);
    }

    if via_cookie && !matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS) {
        let ok = req
            .headers()
            .get(CSRF_HEADER)
            .and_then(|v| v.to_str().ok())
            .map(|v| v == CSRF_VALUE)
            .unwrap_or(false);
        if !ok {
            return Err(ApiError::Forbidden("missing CSRF header".into()));
        }
    }

    let found = db::find_session(&state.db(), &hash_token(&token))?;
    match found {
        Some(s) => Ok(AuthUser {
            id: s.user.id,
            username: s.user.username,
            role: s.user.role,
            session_id: s.session_id,
            via_cookie,
        }),
        None => Err(ApiError::Unauthorized),
    }
}

impl FromRequest for AuthUser {
    type Error = ApiError;
    type Future = Ready<Result<Self, Self::Error>>;

    fn from_request(req: &HttpRequest, _: &mut Payload) -> Self::Future {
        ready(authenticate(req))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_roundtrip() {
        let h = hash_password("correct horse battery").unwrap();
        assert!(verify_password(&h, "correct horse battery"));
        assert!(!verify_password(&h, "wrong"));
        assert!(!verify_password("not-a-hash", "x"));
    }

    #[test]
    fn tokens_and_passwords() {
        let (t, h) = new_token();
        assert!(t.starts_with("hsm_"));
        assert_eq!(hash_token(&t), h);
        let p = random_password(20);
        assert_eq!(p.len(), 20);
        assert_ne!(p, random_password(20));
    }

    #[test]
    fn validators() {
        assert!(validate_username("admin").is_ok());
        assert!(validate_username("bad name").is_err());
        assert!(validate_password("short").is_err());
        assert!(validate_password("long-enough-1").is_ok());
    }
}
