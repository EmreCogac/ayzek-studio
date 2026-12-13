// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use crate::auth::*;
use crate::error::*;
use crate::state::AppState;
use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use ayzek_core::AppError;
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Serialize)]
pub struct UserView {
    pub id: uuid::Uuid,
    pub email: String,
    pub display_name: String,
    pub role: Role,
}

impl From<&AuthUser> for UserView {
    fn from(u: &AuthUser) -> Self {
        UserView {
            id: u.id,
            email: u.email.clone(),
            display_name: u.display_name.clone(),
            role: u.role,
        }
    }
}

fn session_response(
    state: &AppState,
    status: StatusCode,
    user: &AuthUser,
    refresh: &str,
) -> ApiResult<Response> {
    let access = issue_access(state, user.id, user.role)?;
    let body = Json(
        json!({"access_token": access, "token_type": "Bearer", "expires_in": state.cfg.access_ttl.as_secs(), "user": UserView::from(user)}),
    );
    let mut resp = (status, body).into_response();
    resp.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&refresh_cookie(state, refresh))
            .map_err(|e| ApiError(AppError::internal(e)))?,
    );
    Ok(resp)
}

/// Kurulum gerekli mi? (hiç kullanıcı yok)
pub async fn status(State(s): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(&s.pool)
        .await?;
    let org: Option<String> = sqlx::query_scalar("SELECT name FROM organization WHERE id = 1")
        .fetch_optional(&s.pool)
        .await?;
    Ok(Json(json!({"setup_required": n == 0, "organization": org})))
}

#[derive(Deserialize)]
pub struct SetupReq {
    pub email: String,
    pub password: String,
    pub org_name: String,
    pub display_name: Option<String>,
}

fn valid_email(e: &str) -> bool {
    let e = e.trim();
    e.len() >= 3 && e.contains('@') && !e.contains(' ')
}

/// İlk kurulum: ilk kullanıcı **owner** olur (K-3). Kullanıcı varsa 409.
pub async fn setup(State(s): State<AppState>, Json(r): Json<SetupReq>) -> ApiResult<Response> {
    if !valid_email(&r.email) || r.org_name.trim().is_empty() {
        return Err(bad("geçerli e-posta ve organizasyon adı gerekli"));
    }
    let hash = hash_password(&r.password)?;
    let mut tx = s.pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(7002)")
        .execute(&mut *tx)
        .await?;
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(&mut *tx)
        .await?;
    if n > 0 {
        return Err(ApiError(AppError::Conflict(
            "kurulum zaten yapılmış".into(),
        )));
    }
    sqlx::query("INSERT INTO organization (id, name) VALUES (1, $1) ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name").bind(r.org_name.trim()).execute(&mut *tx).await?;
    let id = ayzek_core::new_id();
    let display = r
        .display_name
        .clone()
        .unwrap_or_else(|| r.email.split('@').next().unwrap_or("owner").to_string());
    sqlx::query("INSERT INTO users (id, email, password_hash, display_name, role) VALUES ($1,$2,$3,$4,'owner')").bind(id).bind(r.email.trim().to_lowercase()).bind(hash).bind(&display).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO audit_log (actor_user_id, action, target_type, target_id) VALUES ($1,'setup','user',$2)").bind(id).bind(id.to_string()).execute(&mut *tx).await?;
    tx.commit().await?;
    let user = AuthUser {
        id,
        email: r.email.trim().to_lowercase(),
        display_name: display,
        role: Role::Owner,
        key_scopes: None,
    };
    let (refresh, _) = issue_refresh(&s, id, None).await?;
    session_response(&s, StatusCode::CREATED, &user, &refresh)
}

#[derive(Deserialize)]
pub struct LoginReq {
    pub email: String,
    pub password: String,
}

pub async fn login(State(s): State<AppState>, Json(r): Json<LoginReq>) -> ApiResult<Response> {
    let email = r.email.trim().to_lowercase();
    if !s.limiter.check(&format!("login:{email}"), 8.0, 6.0) {
        return Err(ApiError(AppError::Provider(
            ayzek_core::ProviderError::RateLimited(
                "çok fazla giriş denemesi; bir süre bekleyin".into(),
            ),
        )));
    }
    let row: Option<(uuid::Uuid, String, String, String, String, String)> = sqlx::query_as("SELECT id, email, password_hash, display_name, role, status FROM users WHERE lower(email) = $1").bind(&email).fetch_optional(&s.pool).await?;
    let Some((id, em, hash, display, role, status)) = row else {
        dummy_verify(&r.password);
        return Err(ApiError(AppError::Unauthorized));
    };
    if status != "active" || !verify_password(&r.password, &hash) {
        return Err(ApiError(AppError::Unauthorized));
    }
    sqlx::query("UPDATE users SET last_login_at = now() WHERE id = $1")
        .bind(id)
        .execute(&s.pool)
        .await?;
    let user = AuthUser {
        id,
        email: em,
        display_name: display,
        role: Role::parse(&role),
        key_scopes: None,
    };
    let (refresh, _) = issue_refresh(&s, id, None).await?;
    session_response(&s, StatusCode::OK, &user, &refresh)
}

pub async fn refresh(State(s): State<AppState>, headers: HeaderMap) -> ApiResult<Response> {
    let presented =
        cookie_value(&headers, "refresh_token").ok_or(ApiError(AppError::Unauthorized))?;
    let (user_id, new_token) = rotate_refresh(&s, &presented).await?;
    let (email, display, role): (String, String, String) =
        sqlx::query_as("SELECT email, display_name, role FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_one(&s.pool)
            .await?;
    let user = AuthUser {
        id: user_id,
        email,
        display_name: display,
        role: Role::parse(&role),
        key_scopes: None,
    };
    session_response(&s, StatusCode::OK, &user, &new_token)
}

pub async fn logout(State(s): State<AppState>, headers: HeaderMap) -> ApiResult<Response> {
    if let Some(t) = cookie_value(&headers, "refresh_token") {
        revoke_refresh(&s, &t).await?;
    }
    let mut resp = Json(json!({"ok": true})).into_response();
    resp.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&clear_cookie()).unwrap(),
    );
    Ok(resp)
}

#[derive(Deserialize)]
pub struct AcceptReq {
    pub token: String,
    pub password: String,
    pub display_name: Option<String>,
}

pub async fn accept_invite(
    State(s): State<AppState>,
    Json(r): Json<AcceptReq>,
) -> ApiResult<Response> {
    let hash = hash_password(&r.password)?;
    let mut tx = s.pool.begin().await?;
    let inv: Option<(uuid::Uuid, String, String)> = sqlx::query_as("SELECT id, email, role FROM invitations WHERE token_hash = $1 AND accepted_at IS NULL AND expires_at > now() FOR UPDATE").bind(sha256(&r.token)).fetch_optional(&mut *tx).await?;
    let Some((inv_id, email, role)) = inv else {
        return Err(bad("davet geçersiz veya süresi dolmuş"));
    };
    let exists: i64 =
        sqlx::query_scalar("SELECT count(*) FROM users WHERE lower(email) = lower($1)")
            .bind(&email)
            .fetch_one(&mut *tx)
            .await?;
    if exists > 0 {
        return Err(ApiError(AppError::Conflict(
            "bu e-posta ile kullanıcı zaten var".into(),
        )));
    }
    let id = ayzek_core::new_id();
    let display = r
        .display_name
        .unwrap_or_else(|| email.split('@').next().unwrap_or("kullanıcı").to_string());
    sqlx::query(
        "INSERT INTO users (id, email, password_hash, display_name, role) VALUES ($1,$2,$3,$4,$5)",
    )
    .bind(id)
    .bind(email.to_lowercase())
    .bind(hash)
    .bind(&display)
    .bind(&role)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE invitations SET accepted_at = now() WHERE id = $1")
        .bind(inv_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO audit_log (actor_user_id, action, target_type, target_id) VALUES ($1,'invite.accept','user',$2)").bind(id).bind(id.to_string()).execute(&mut *tx).await?;
    tx.commit().await?;
    let user = AuthUser {
        id,
        email: email.to_lowercase(),
        display_name: display,
        role: Role::parse(&role),
        key_scopes: None,
    };
    let (refresh, _) = issue_refresh(&s, id, None).await?;
    session_response(&s, StatusCode::CREATED, &user, &refresh)
}

pub async fn me(user: AuthUser) -> Json<serde_json::Value> {
    Json(
        json!({"user": UserView::from(&user), "via_api_key": user.key_scopes.is_some(), "scopes": user.key_scopes}),
    )
}
