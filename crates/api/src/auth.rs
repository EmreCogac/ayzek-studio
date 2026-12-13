// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Kimlik: argon2id parola, kısa ömürlü JWT + rotasyonlu refresh, hash'li API key (ADR-0008).
use crate::error::{bad, forbidden, ApiError, ApiResult};
use crate::state::AppState;
use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use ayzek_core::AppError;
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use secrecy::ExposeSecret;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Owner,
    Admin,
    Member,
}

impl Role {
    pub fn parse(s: &str) -> Role {
        match s {
            "owner" => Role::Owner,
            "admin" => Role::Admin,
            _ => Role::Member,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Owner => "owner",
            Role::Admin => "admin",
            Role::Member => "member",
        }
    }
}

pub const ALL_SCOPES: &[&str] = &[
    "jobs:read",
    "jobs:write",
    "assets:read",
    "assets:write",
    "models:read",
    "costs:read",
];

pub fn hash_password(pw: &str) -> Result<String, ApiError> {
    if pw.chars().count() < 10 {
        return Err(bad("parola en az 10 karakter olmalı"));
    }
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(pw.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| ApiError(AppError::internal(e)))
}

pub fn verify_password(pw: &str, hash: &str) -> bool {
    PasswordHash::new(hash)
        .map(|h| Argon2::default().verify_password(pw.as_bytes(), &h).is_ok())
        .unwrap_or(false)
}

/// Kullanıcı yokken de aynı maliyette doğrulama yapmak için (zamanlama sızıntısı).
pub fn dummy_verify(pw: &str) {
    static DUMMY: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let h = DUMMY.get_or_init(|| hash_password("dummy-password-not-used").unwrap_or_default());
    let _ = verify_password(pw, h);
}

pub fn sha256(s: &str) -> Vec<u8> {
    Sha256::digest(s.as_bytes()).to_vec()
}

#[derive(Debug, Serialize, Deserialize)]
struct Claims {
    sub: String,
    role: String,
    exp: usize,
    iat: usize,
    jti: String,
}

pub fn issue_access(state: &AppState, user_id: Uuid, role: Role) -> Result<String, ApiError> {
    let now = chrono::Utc::now().timestamp() as usize;
    let claims = Claims {
        sub: user_id.to_string(),
        role: role.as_str().into(),
        iat: now,
        exp: now + state.cfg.access_ttl.as_secs() as usize,
        jti: Uuid::new_v4().to_string(),
    };
    encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(state.cfg.jwt_secret.expose_secret().as_bytes()),
    )
    .map_err(|e| ApiError(AppError::internal(e)))
}

fn decode_access(state: &AppState, token: &str) -> Option<Uuid> {
    let mut v = Validation::default();
    v.leeway = 5;
    decode::<Claims>(
        token,
        &DecodingKey::from_secret(state.cfg.jwt_secret.expose_secret().as_bytes()),
        &v,
    )
    .ok()
    .and_then(|d| Uuid::parse_str(&d.claims.sub).ok())
}

/// Yeni refresh token oluşturur (yeni ya da mevcut aile için).
pub async fn issue_refresh(
    state: &AppState,
    user_id: Uuid,
    family: Option<Uuid>,
) -> Result<(String, Uuid), ApiError> {
    let token = ayzek_core::crypto::random_token(32);
    let id = ayzek_core::new_id();
    let fam = family.unwrap_or_else(ayzek_core::new_id);
    sqlx::query("INSERT INTO refresh_tokens (id, user_id, family_id, token_hash, expires_at) VALUES ($1,$2,$3,$4, now() + make_interval(secs => $5))")
        .bind(id)
        .bind(user_id)
        .bind(fam)
        .bind(sha256(&token))
        .bind(state.cfg.refresh_ttl.as_secs_f64())
        .execute(&state.pool)
        .await?;
    Ok((token, id))
}

/// Refresh rotasyonu: kullanılmış token tekrar gelirse tüm aile iptal (çalıntı tespiti).
pub async fn rotate_refresh(state: &AppState, presented: &str) -> Result<(Uuid, String), ApiError> {
    let row: Option<(Uuid, Uuid, Uuid, bool, bool)> =
        sqlx::query_as("SELECT id, user_id, family_id, revoked_at IS NOT NULL, expires_at < now() FROM refresh_tokens WHERE token_hash = $1").bind(sha256(presented)).fetch_optional(&state.pool).await?;
    let Some((id, user_id, family, revoked, expired)) = row else {
        return Err(ApiError(AppError::Unauthorized));
    };
    if revoked {
        sqlx::query("UPDATE refresh_tokens SET revoked_at = COALESCE(revoked_at, now()) WHERE family_id = $1").bind(family).execute(&state.pool).await?;
        tracing::warn!(%user_id, "refresh token yeniden kullanıldı; aile iptal edildi");
        return Err(ApiError(AppError::Unauthorized));
    }
    if expired {
        return Err(ApiError(AppError::Unauthorized));
    }
    let active: bool = sqlx::query_scalar("SELECT status = 'active' FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(&state.pool)
        .await?
        .unwrap_or(false);
    if !active {
        return Err(ApiError(AppError::Unauthorized));
    }
    let (new_token, new_id) = issue_refresh(state, user_id, Some(family)).await?;
    sqlx::query("UPDATE refresh_tokens SET revoked_at = now(), replaced_by = $2 WHERE id = $1")
        .bind(id)
        .bind(new_id)
        .execute(&state.pool)
        .await?;
    Ok((user_id, new_token))
}

pub async fn revoke_refresh(state: &AppState, presented: &str) -> Result<(), ApiError> {
    sqlx::query("UPDATE refresh_tokens SET revoked_at = COALESCE(revoked_at, now()) WHERE family_id = (SELECT family_id FROM refresh_tokens WHERE token_hash = $1)").bind(sha256(presented)).execute(&state.pool).await?;
    Ok(())
}

pub fn refresh_cookie(state: &AppState, token: &str) -> String {
    format!(
        "refresh_token={token}; HttpOnly; SameSite=Strict; Path=/api/auth; Max-Age={}{}",
        state.cfg.refresh_ttl.as_secs(),
        if state.cfg.cookie_secure {
            "; Secure"
        } else {
            ""
        }
    )
}

pub fn clear_cookie() -> String {
    "refresh_token=; HttpOnly; SameSite=Strict; Path=/api/auth; Max-Age=0".to_string()
}

pub fn cookie_value(parts: &axum::http::HeaderMap, name: &str) -> Option<String> {
    let h = parts.get(axum::http::header::COOKIE)?.to_str().ok()?;
    h.split(';')
        .filter_map(|c| c.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.to_string())
}

/// Yeni platform API key'i: `ayzek_<prefix8>_<secret>`. Düz metin yalnızca bir kez döner.
pub async fn create_api_key(
    state: &AppState,
    user_id: Uuid,
    name: &str,
    scopes: &[String],
    expires_days: Option<i64>,
) -> Result<(Uuid, String), ApiError> {
    for s in scopes {
        if !ALL_SCOPES.contains(&s.as_str()) {
            return Err(bad(format!("bilinmeyen scope: {s}")));
        }
    }
    let prefix = hex::encode(&Uuid::new_v4().as_bytes()[..4]);
    let secret = ayzek_core::crypto::random_token(24);
    let full = format!("ayzek_{prefix}_{secret}");
    let id = ayzek_core::new_id();
    sqlx::query("INSERT INTO api_keys (id, user_id, name, prefix, key_hash, scopes, expires_at) VALUES ($1,$2,$3,$4,$5,$6, CASE WHEN $7::bigint IS NULL THEN NULL ELSE now() + make_interval(days => $7::int) END)")
        .bind(id)
        .bind(user_id)
        .bind(name)
        .bind(&prefix)
        .bind(sha256(&secret))
        .bind(scopes)
        .bind(expires_days)
        .execute(&state.pool)
        .await?;
    Ok((id, full))
}

#[derive(Debug, Clone)]
pub struct AuthUser {
    pub id: Uuid,
    pub email: String,
    pub display_name: String,
    pub role: Role,
    /// API key ile geldiyse scope listesi; oturum (JWT) için `None`.
    pub key_scopes: Option<Vec<String>>,
}

impl AuthUser {
    pub fn is_admin(&self) -> bool {
        matches!(self.role, Role::Owner | Role::Admin)
    }
    pub fn require_admin(&self) -> ApiResult<()> {
        if self.key_scopes.is_some() {
            return Err(forbidden("yönetim işlemleri API anahtarıyla yapılamaz"));
        }
        if self.is_admin() {
            Ok(())
        } else {
            Err(forbidden("bu işlem için yönetici yetkisi gerekir"))
        }
    }
    pub fn require_owner(&self) -> ApiResult<()> {
        if self.key_scopes.is_none() && self.role == Role::Owner {
            Ok(())
        } else {
            Err(forbidden(
                "bu işlem yalnızca sahip (owner) tarafından yapılabilir",
            ))
        }
    }
    /// Yalnızca tarayıcı oturumu (API key değil).
    pub fn require_session(&self) -> ApiResult<()> {
        if self.key_scopes.is_some() {
            Err(forbidden("bu işlem API anahtarıyla yapılamaz"))
        } else {
            Ok(())
        }
    }
    pub fn require_scope(&self, scope: &str) -> ApiResult<()> {
        match &self.key_scopes {
            None => Ok(()),
            Some(s) if s.iter().any(|x| x == scope) => Ok(()),
            Some(_) => Err(forbidden(format!("API anahtarında '{scope}' yetkisi yok"))),
        }
    }
}

async fn user_by_id(state: &AppState, id: Uuid) -> Result<Option<AuthUser>, sqlx::Error> {
    let r: Option<(Uuid, String, String, String, String)> =
        sqlx::query_as("SELECT id, email, display_name, role, status FROM users WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.pool)
            .await?;
    Ok(r.filter(|u| u.4 == "active").map(|u| AuthUser {
        id: u.0,
        email: u.1,
        display_name: u.2,
        role: Role::parse(&u.3),
        key_scopes: None,
    }))
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let unauth = || ApiError(AppError::Unauthorized);
        let h = parts
            .headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(unauth)?;
        let token = h.strip_prefix("Bearer ").ok_or_else(unauth)?.trim();
        let user = if let Some(rest) = token.strip_prefix("ayzek_") {
            let (prefix, secret) = rest.split_once('_').ok_or_else(unauth)?;
            let row: Option<(Uuid, Uuid, Vec<u8>, Vec<String>, bool, bool)> = sqlx::query_as("SELECT id, user_id, key_hash, scopes, revoked_at IS NOT NULL, COALESCE(expires_at < now(), false) FROM api_keys WHERE prefix = $1").bind(prefix).fetch_optional(&state.pool).await?;
            let (key_id, user_id, key_hash, scopes, revoked, expired) = row.ok_or_else(unauth)?;
            use subtle::ConstantTimeEq;
            if revoked || expired || !bool::from(key_hash.ct_eq(&sha256(secret))) {
                return Err(unauth());
            }
            let _ = sqlx::query("UPDATE api_keys SET last_used_at = now() WHERE id = $1 AND (last_used_at IS NULL OR last_used_at < now() - interval '1 minute')").bind(key_id).execute(&state.pool).await;
            let mut u = user_by_id(state, user_id).await?.ok_or_else(unauth)?;
            u.key_scopes = Some(scopes);
            u
        } else {
            let id = decode_access(state, token).ok_or_else(unauth)?;
            user_by_id(state, id).await?.ok_or_else(unauth)?
        };
        if !state.limiter.check(&format!("u:{}", user.id), 240.0, 240.0) {
            return Err(ApiError(AppError::Provider(
                ayzek_core::ProviderError::RateLimited("istek sınırı aşıldı".into()),
            )));
        }
        Ok(user)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_hash_roundtrip_and_min_length() {
        let h = hash_password("uzun-bir-parola-123").unwrap();
        assert!(h.starts_with("$argon2id$"));
        assert!(verify_password("uzun-bir-parola-123", &h));
        assert!(!verify_password("yanlis-parola-123", &h));
        assert!(hash_password("kisa").is_err());
        assert!(!verify_password("x", "bozuk-hash"));
    }

    #[test]
    fn cookie_parsing() {
        let mut h = axum::http::HeaderMap::new();
        h.insert(
            axum::http::header::COOKIE,
            "a=1; refresh_token=abc; b=2".parse().unwrap(),
        );
        assert_eq!(cookie_value(&h, "refresh_token").as_deref(), Some("abc"));
        assert_eq!(cookie_value(&h, "yok"), None);
    }
}
