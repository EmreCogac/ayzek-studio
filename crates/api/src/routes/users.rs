// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use crate::auth::*;
use crate::error::*;
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::Json;
use ayzek_core::AppError;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::FromRow;
use uuid::Uuid;

#[derive(Serialize, FromRow)]
pub struct UserRow {
    pub id: Uuid,
    pub email: String,
    pub display_name: String,
    pub role: String,
    pub status: String,
    pub last_login_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

pub async fn list(u: AuthUser, State(s): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    u.require_admin()?;
    let rows: Vec<UserRow> = sqlx::query_as("SELECT id, email, display_name, role, status, last_login_at, created_at FROM users ORDER BY created_at").fetch_all(&s.pool).await?;
    let inv: Vec<(Uuid, String, String, DateTime<Utc>)> = sqlx::query_as("SELECT id, email, role, expires_at FROM invitations WHERE accepted_at IS NULL AND expires_at > now() ORDER BY created_at DESC").fetch_all(&s.pool).await?;
    Ok(Json(
        json!({"users": rows, "invitations": inv.iter().map(|i| json!({"id": i.0, "email": i.1, "role": i.2, "expires_at": i.3})).collect::<Vec<_>>()}),
    ))
}

#[derive(Deserialize)]
pub struct InviteReq {
    pub email: String,
    #[serde(default = "member")]
    pub role: String,
}
fn member() -> String {
    "member".into()
}

/// Davet: token yalnızca bu yanıtta görünür (DB'de hash'li). Açık kayıt yoktur (K-3).
pub async fn invite(
    u: AuthUser,
    State(s): State<AppState>,
    Json(r): Json<InviteReq>,
) -> ApiResult<Json<serde_json::Value>> {
    u.require_admin()?;
    if !matches!(r.role.as_str(), "admin" | "member") {
        return Err(bad("rol 'admin' veya 'member' olmalı"));
    }
    if r.role == "admin" && u.role != Role::Owner {
        return Err(forbidden(
            "yönetici daveti yalnızca sahip tarafından yapılabilir",
        ));
    }
    let email = r.email.trim().to_lowercase();
    if !email.contains('@') {
        return Err(bad("geçersiz e-posta"));
    }
    let exists: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE lower(email) = $1")
        .bind(&email)
        .fetch_one(&s.pool)
        .await?;
    if exists > 0 {
        return Err(ApiError(AppError::Conflict(
            "bu e-posta ile kullanıcı zaten var".into(),
        )));
    }
    let token = ayzek_core::crypto::random_token(24);
    let id = ayzek_core::new_id();
    sqlx::query("INSERT INTO invitations (id, email, role, token_hash, invited_by, expires_at) VALUES ($1,$2,$3,$4,$5, now() + interval '7 days')").bind(id).bind(&email).bind(&r.role).bind(sha256(&token)).bind(u.id).execute(&s.pool).await?;
    sqlx::query("INSERT INTO audit_log (actor_user_id, action, target_type, target_id, meta) VALUES ($1,'invite.create','invitation',$2,$3)").bind(u.id).bind(id.to_string()).bind(json!({"email": email, "role": r.role})).execute(&s.pool).await?;
    Ok(Json(
        json!({"id": id, "email": email, "role": r.role, "token": token, "accept_path": format!("/accept-invite?token={token}")}),
    ))
}

pub async fn revoke_invite(
    u: AuthUser,
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<serde_json::Value>> {
    u.require_admin()?;
    sqlx::query("DELETE FROM invitations WHERE id = $1 AND accepted_at IS NULL")
        .bind(id)
        .execute(&s.pool)
        .await?;
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
pub struct PatchUser {
    pub role: Option<String>,
    pub status: Option<String>,
    pub display_name: Option<String>,
}

pub async fn patch(
    u: AuthUser,
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Json(p): Json<PatchUser>,
) -> ApiResult<Json<serde_json::Value>> {
    u.require_admin()?;
    let target: Option<(String,)> = sqlx::query_as("SELECT role FROM users WHERE id = $1")
        .bind(id)
        .fetch_optional(&s.pool)
        .await?;
    let Some((target_role,)) = target else {
        return Err(not_found("kullanıcı"));
    };
    if target_role == "owner" && u.role != Role::Owner {
        return Err(forbidden("sahip hesabı değiştirilemez"));
    }
    if let Some(r) = &p.role {
        if !matches!(r.as_str(), "admin" | "member") {
            return Err(bad(
                "rol 'admin' veya 'member' olmalı (sahip devri ayrı işlemdir)",
            ));
        }
        if u.role != Role::Owner {
            return Err(forbidden(
                "rol değişikliği yalnızca sahip tarafından yapılabilir",
            ));
        }
        if target_role == "owner" {
            return Err(bad("sahibin rolü değiştirilemez"));
        }
    }
    if let Some(st) = &p.status {
        if !matches!(st.as_str(), "active" | "disabled") {
            return Err(bad("durum 'active' veya 'disabled' olmalı"));
        }
        if id == u.id {
            return Err(bad("kendi hesabınızı devre dışı bırakamazsınız"));
        }
    }
    sqlx::query("UPDATE users SET role = COALESCE($2, role), status = COALESCE($3, status), display_name = COALESCE($4, display_name) WHERE id = $1").bind(id).bind(&p.role).bind(&p.status).bind(&p.display_name).execute(&s.pool).await?;
    if p.status.as_deref() == Some("disabled") {
        sqlx::query(
            "UPDATE refresh_tokens SET revoked_at = COALESCE(revoked_at, now()) WHERE user_id = $1",
        )
        .bind(id)
        .execute(&s.pool)
        .await?;
    }
    sqlx::query("INSERT INTO audit_log (actor_user_id, action, target_type, target_id, meta) VALUES ($1,'user.update','user',$2,$3)").bind(u.id).bind(id.to_string()).bind(json!({"role": p.role, "status": p.status})).execute(&s.pool).await?;
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
pub struct NewKey {
    pub name: String,
    #[serde(default)]
    pub scopes: Vec<String>,
    pub expires_days: Option<i64>,
}

#[derive(Serialize, FromRow)]
pub struct KeyRow {
    pub id: Uuid,
    pub name: String,
    pub prefix: String,
    pub scopes: Vec<String>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub expires_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

pub async fn list_keys(u: AuthUser, State(s): State<AppState>) -> ApiResult<Json<Vec<KeyRow>>> {
    u.require_session()?;
    Ok(Json(sqlx::query_as("SELECT id, name, prefix, scopes, last_used_at, expires_at, revoked_at, created_at FROM api_keys WHERE user_id = $1 ORDER BY created_at DESC").bind(u.id).fetch_all(&s.pool).await?))
}

pub async fn create_key(
    u: AuthUser,
    State(s): State<AppState>,
    Json(k): Json<NewKey>,
) -> ApiResult<Json<serde_json::Value>> {
    u.require_session()?;
    if k.name.trim().is_empty() {
        return Err(bad("anahtar adı gerekli"));
    }
    let scopes = if k.scopes.is_empty() {
        ALL_SCOPES.iter().map(|s| s.to_string()).collect()
    } else {
        k.scopes
    };
    let (id, full) = create_api_key(&s, u.id, k.name.trim(), &scopes, k.expires_days).await?;
    Ok(Json(
        json!({"id": id, "key": full, "scopes": scopes, "note": "anahtar yalnızca şimdi gösterilir"}),
    ))
}

pub async fn revoke_key(
    u: AuthUser,
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<serde_json::Value>> {
    u.require_session()?;
    let r = sqlx::query("UPDATE api_keys SET revoked_at = now() WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL").bind(id).bind(u.id).execute(&s.pool).await?;
    if r.rows_affected() == 0 {
        return Err(not_found("anahtar"));
    }
    Ok(Json(json!({"ok": true})))
}
