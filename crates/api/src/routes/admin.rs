// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use crate::auth::AuthUser;
use crate::error::*;
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::Json;
use ayzek_registry::query::{self, AdminPatch};
use chrono::{DateTime, Utc};
use secrecy::SecretString;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

pub async fn providers(u: AuthUser, State(s): State<AppState>) -> ApiResult<Json<Value>> {
    u.require_admin()?;
    let mut out = Vec::new();
    for id in s.jobs.providers.ids() {
        let p = s.jobs.providers.get(&id).expect("kayıtlı");
        let row: Option<(bool, String, Option<DateTime<Utc>>, Option<i64>, Option<DateTime<Utc>>)> =
            sqlx::query_as("SELECT enabled, mode, last_catalog_sync_at, last_balance_usd_micro, balance_checked_at FROM providers WHERE id = $1").bind(&id).fetch_optional(&s.pool).await?;
        let cred: Option<(String, String)> =
            sqlx::query_as("SELECT last4, status FROM provider_credentials WHERE provider_id = $1")
                .bind(&id)
                .fetch_optional(&s.pool)
                .await?;
        let models: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM provider_models WHERE provider_id = $1 AND removed_at IS NULL",
        )
        .bind(&id)
        .fetch_one(&s.pool)
        .await?;
        let env_key = s.cfg.env_keys.get(&id).copied().unwrap_or(false);
        out.push(json!({
            "id": id, "capabilities": p.capabilities(), "models": models, "configured": p.is_configured(),
            "enabled": row.as_ref().map(|r| r.0).unwrap_or(true), "mode": row.as_ref().map(|r| r.1.clone()).unwrap_or_else(|| "live".into()),
            "last_catalog_sync_at": row.as_ref().and_then(|r| r.2), "balance_usd_micro": row.as_ref().and_then(|r| r.3), "balance_checked_at": row.as_ref().and_then(|r| r.4),
            "key": {"source": if cred.is_some() { "database" } else if env_key { "environment" } else { "none" }, "last4": cred.as_ref().map(|c| c.0.clone()), "status": cred.map(|c| c.1)},
        }));
    }
    Ok(Json(json!(out)))
}

#[derive(Deserialize)]
pub struct KeyReq {
    pub api_key: String,
}

/// Sağlayıcı anahtarını (kurulumun anahtarı) şifreli kaydeder. Anahtar asla geri dönmez.
pub async fn set_key(
    u: AuthUser,
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(k): Json<KeyReq>,
) -> ApiResult<Json<Value>> {
    u.require_admin()?;
    if s.jobs.providers.get(&id).is_none() {
        return Err(not_found("sağlayıcı"));
    }
    let key = k.api_key.trim().to_string();
    if key.len() < 8 {
        return Err(bad("anahtar çok kısa"));
    }
    let (ct, nonce) = s.master_key.encrypt(key.as_bytes(), id.as_bytes());
    let last4: String = key
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    sqlx::query(
        "INSERT INTO provider_credentials (id, provider_id, ciphertext, nonce, key_version, last4, status) VALUES ($1,$2,$3,$4,1,$5,'active')
         ON CONFLICT (provider_id) DO UPDATE SET ciphertext = EXCLUDED.ciphertext, nonce = EXCLUDED.nonce, last4 = EXCLUDED.last4, status = 'active', updated_at = now()",
    )
    .bind(ayzek_core::new_id())
    .bind(&id)
    .bind(ct)
    .bind(nonce)
    .bind(&last4)
    .execute(&s.pool)
    .await?;
    if let Some(h) = s.key_hooks.get(&id) {
        h(Some(SecretString::from(key)));
    }
    // Anahtar girildi: ilk katalog senkronunu başlat (anahtar yokken hiçbir istek atılmaz)
    let _ = ayzek_jobs::handlers::periodic::sync_now(&s.jobs, &id, false).await;
    sqlx::query("INSERT INTO audit_log (actor_user_id, action, target_type, target_id) VALUES ($1,'provider.key.set','provider',$2)").bind(u.id).bind(&id).execute(&s.pool).await?;
    Ok(Json(json!({"ok": true, "last4": last4})))
}

pub async fn delete_key(
    u: AuthUser,
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    u.require_admin()?;
    sqlx::query("DELETE FROM provider_credentials WHERE provider_id = $1")
        .bind(&id)
        .execute(&s.pool)
        .await?;
    if let Some(h) = s.key_hooks.get(&id) {
        h(None);
    }
    sqlx::query("INSERT INTO audit_log (actor_user_id, action, target_type, target_id) VALUES ($1,'provider.key.delete','provider',$2)").bind(u.id).bind(&id).execute(&s.pool).await?;
    Ok(Json(json!({"ok": true})))
}

/// Yönetici tetiklemeli bağlantı testi (sağlayıcı bakiyesini sorgular).
pub async fn test_provider(
    u: AuthUser,
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    u.require_admin()?;
    let p = s
        .jobs
        .providers
        .get(&id)
        .ok_or_else(|| not_found("sağlayıcı"))?;
    let b = p.account_balance().await?;
    Ok(Json(
        json!({"ok": true, "balance_usd_micro": b.usd.map(|x| x.micro())}),
    ))
}

#[derive(Deserialize)]
pub struct PatchProvider {
    pub enabled: Option<bool>,
    pub mode: Option<String>,
}

pub async fn patch_provider(
    u: AuthUser,
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(p): Json<PatchProvider>,
) -> ApiResult<Json<Value>> {
    u.require_admin()?;
    if let Some(m) = &p.mode {
        if !matches!(m.as_str(), "sandbox" | "live") {
            return Err(bad("mod 'sandbox' veya 'live' olmalı"));
        }
    }
    sqlx::query("INSERT INTO providers (id, display_name) VALUES ($1,$1) ON CONFLICT DO NOTHING")
        .bind(&id)
        .execute(&s.pool)
        .await?;
    sqlx::query("UPDATE providers SET enabled = COALESCE($2, enabled), mode = COALESCE($3, mode) WHERE id = $1").bind(&id).bind(p.enabled).bind(&p.mode).execute(&s.pool).await?;
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize, Default)]
pub struct SyncReq {
    pub provider: Option<String>,
    #[serde(default)]
    pub force: bool,
}

/// "Şimdi senkronize et": worker'a görev düşer (api rolü sağlayıcıya doğrudan gitmez).
pub async fn sync(
    u: AuthUser,
    State(s): State<AppState>,
    body: Option<Json<SyncReq>>,
) -> ApiResult<Json<Value>> {
    u.require_admin()?;
    let r = body.map(|b| b.0).unwrap_or_default();
    let ids = match r.provider {
        Some(p) => vec![p],
        None => s.jobs.providers.ids(),
    };
    for id in &ids {
        ayzek_jobs::handlers::periodic::sync_now(&s.jobs, id, r.force).await?;
    }
    Ok(Json(json!({"queued": ids})))
}

pub async fn patch_model(
    u: AuthUser,
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Json(p): Json<AdminPatch>,
) -> ApiResult<Json<Value>> {
    u.require_admin()?;
    query::get_model(&s.pool, id)
        .await?
        .ok_or_else(|| not_found("model"))?;
    query::set_admin_settings(&s.pool, id, &p).await?;
    sqlx::query("INSERT INTO audit_log (actor_user_id, action, target_type, target_id, meta) VALUES ($1,'model.admin','model',$2,$3)").bind(u.id).bind(id.to_string()).bind(json!({"hidden": p.hidden, "display_name": p.display_name_override, "category": p.category_override})).execute(&s.pool).await?;
    Ok(Json(json!(query::get_model(&s.pool, id).await?)))
}

#[derive(Deserialize)]
pub struct AuditQ {
    pub limit: Option<i64>,
}

pub async fn audit(
    u: AuthUser,
    State(s): State<AppState>,
    Query(q): Query<AuditQ>,
) -> ApiResult<Json<Value>> {
    u.require_admin()?;
    let rows: Vec<(i64, Option<Uuid>, String, Option<String>, Option<String>, Value, DateTime<Utc>)> =
        sqlx::query_as("SELECT id, actor_user_id, action, target_type, target_id, meta, at FROM audit_log ORDER BY id DESC LIMIT $1").bind(q.limit.unwrap_or(100).clamp(1, 500)).fetch_all(&s.pool).await?;
    Ok(Json(json!(rows.iter().map(|r| json!({"id": r.0, "actor": r.1, "action": r.2, "target_type": r.3, "target_id": r.4, "meta": r.5, "at": r.6})).collect::<Vec<_>>())))
}

pub async fn queue_stats(u: AuthUser, State(s): State<AppState>) -> ApiResult<Json<Value>> {
    u.require_admin()?;
    let rows: Vec<(String, String, i64)> =
        sqlx::query_as("SELECT kind, state, count(*) FROM tasks GROUP BY 1,2 ORDER BY 1,2")
            .fetch_all(&s.pool)
            .await?;
    let jobs: Vec<(String, i64)> =
        sqlx::query_as("SELECT status, count(*) FROM jobs WHERE deleted_at IS NULL GROUP BY 1")
            .fetch_all(&s.pool)
            .await?;
    Ok(Json(
        json!({"tasks": rows.iter().map(|r| json!({"kind": r.0, "state": r.1, "count": r.2})).collect::<Vec<_>>(), "jobs": jobs.iter().map(|r| json!({"status": r.0, "count": r.1})).collect::<Vec<_>>()}),
    ))
}
