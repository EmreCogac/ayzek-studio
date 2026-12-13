// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetKind {
    Image,
    Video,
    Audio,
}

impl AssetKind {
    pub fn as_str(self) -> &'static str {
        match self {
            AssetKind::Image => "image",
            AssetKind::Video => "video",
            AssetKind::Audio => "audio",
        }
    }
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct Asset {
    pub id: Uuid,
    pub owner_user_id: Option<Uuid>,
    pub kind: String,
    pub mime: String,
    pub name: String,
    pub size_bytes: i64,
    pub duration_ms: Option<i32>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub fps: Option<f64>,
    pub has_audio: Option<bool>,
    pub sha256: String,
    pub storage_key: String,
    pub thumbnail_asset_id: Option<Uuid>,
    pub source: String,
    pub source_job_id: Option<Uuid>,
    pub moderation_status: String,
    pub created_at: DateTime<Utc>,
    pub deleted_at: Option<DateTime<Utc>>,
}

pub struct NewAsset {
    pub owner_user_id: Option<Uuid>,
    pub kind: AssetKind,
    pub mime: String,
    pub name: String,
    pub size_bytes: i64,
    pub duration_ms: Option<i32>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub fps: Option<f64>,
    pub has_audio: Option<bool>,
    pub sha256: String,
    pub storage_key: String,
    pub thumbnail_asset_id: Option<Uuid>,
    pub source: String,
    pub source_job_id: Option<Uuid>,
    pub moderation_status: String,
}

const COLS: &str = "id, owner_user_id, kind, mime, name, size_bytes, duration_ms, width, height, fps, has_audio, sha256, storage_key, thumbnail_asset_id, source, source_job_id, moderation_status, created_at, deleted_at";

pub async fn insert(pool: &PgPool, a: &NewAsset) -> Result<Asset, sqlx::Error> {
    let id = ayzek_core::new_id();
    sqlx::query_as::<_, Asset>(&format!(
        "INSERT INTO assets (id, owner_user_id, kind, mime, name, size_bytes, duration_ms, width, height, fps, has_audio, sha256, storage_key, thumbnail_asset_id, source, source_job_id, moderation_status)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17) RETURNING {COLS}"
    ))
    .bind(id)
    .bind(a.owner_user_id)
    .bind(a.kind.as_str())
    .bind(&a.mime)
    .bind(&a.name)
    .bind(a.size_bytes)
    .bind(a.duration_ms)
    .bind(a.width)
    .bind(a.height)
    .bind(a.fps)
    .bind(a.has_audio)
    .bind(&a.sha256)
    .bind(&a.storage_key)
    .bind(a.thumbnail_asset_id)
    .bind(&a.source)
    .bind(a.source_job_id)
    .bind(&a.moderation_status)
    .fetch_one(pool)
    .await
}

pub async fn get(pool: &PgPool, id: Uuid) -> Result<Option<Asset>, sqlx::Error> {
    sqlx::query_as::<_, Asset>(&format!(
        "SELECT {COLS} FROM assets WHERE id = $1 AND deleted_at IS NULL"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await
}

pub async fn get_any(pool: &PgPool, id: Uuid) -> Result<Option<Asset>, sqlx::Error> {
    sqlx::query_as::<_, Asset>(&format!("SELECT {COLS} FROM assets WHERE id = $1"))
        .bind(id)
        .fetch_optional(pool)
        .await
}

/// `owner = None` → tüm organizasyon (owner/admin görünümü).
pub async fn list(
    pool: &PgPool,
    owner: Option<Uuid>,
    kind: Option<&str>,
    source: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<Vec<Asset>, sqlx::Error> {
    sqlx::query_as::<_, Asset>(&format!(
        "SELECT {COLS} FROM assets WHERE deleted_at IS NULL AND source <> 'derived'
         AND ($1::uuid IS NULL OR owner_user_id = $1) AND ($2::text IS NULL OR kind = $2) AND ($3::text IS NULL OR source = $3)
         ORDER BY created_at DESC, id DESC LIMIT $4 OFFSET $5"
    ))
    .bind(owner)
    .bind(kind)
    .bind(source)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await
}

pub async fn soft_delete(pool: &PgPool, id: Uuid) -> Result<bool, sqlx::Error> {
    let r =
        sqlx::query("UPDATE assets SET deleted_at = now() WHERE id = $1 AND deleted_at IS NULL")
            .bind(id)
            .execute(pool)
            .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn set_moderation(pool: &PgPool, id: Uuid, status: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE assets SET moderation_status = $2 WHERE id = $1")
        .bind(id)
        .bind(status)
        .execute(pool)
        .await?;
    Ok(())
}

/// Aynı blob'a işaret eden silinmemiş asset sayısı.
pub async fn live_refs(pool: &PgPool, storage_key: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT count(*) FROM assets WHERE storage_key = $1 AND deleted_at IS NULL")
        .bind(storage_key)
        .fetch_one(pool)
        .await
}

/// Aynı içerikli, aynı kaynaktan zaten kayıtlı bir job çıktısı var mı? (aynalama idempotency)
pub async fn find_job_output_by_sha(
    pool: &PgPool,
    job_id: Uuid,
    sha: &str,
) -> Result<Option<Asset>, sqlx::Error> {
    sqlx::query_as::<_, Asset>(&format!("SELECT {COLS} FROM assets WHERE source_job_id = $1 AND sha256 = $2 AND source = 'job_output' AND deleted_at IS NULL LIMIT 1"))
        .bind(job_id)
        .bind(sha)
        .fetch_optional(pool)
        .await
}

pub async fn provider_url(
    pool: &PgPool,
    asset_id: Uuid,
    provider: &str,
) -> Result<Option<(String, DateTime<Utc>)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT url, expires_at FROM asset_provider_urls WHERE asset_id = $1 AND provider_id = $2",
    )
    .bind(asset_id)
    .bind(provider)
    .fetch_optional(pool)
    .await
}

pub async fn put_provider_url(
    pool: &PgPool,
    asset_id: Uuid,
    provider: &str,
    url: &str,
    expires_at: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO asset_provider_urls (asset_id, provider_id, url, expires_at) VALUES ($1,$2,$3,$4)
         ON CONFLICT (asset_id, provider_id) DO UPDATE SET url = EXCLUDED.url, expires_at = EXCLUDED.expires_at",
    )
    .bind(asset_id)
    .bind(provider)
    .bind(url)
    .bind(expires_at)
    .execute(pool)
    .await?;
    Ok(())
}
