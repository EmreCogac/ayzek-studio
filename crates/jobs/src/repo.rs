// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct JobRow {
    pub id: Uuid,
    pub user_id: Uuid,
    pub kind: String,
    pub title: String,
    pub parent_job_id: Option<Uuid>,
    pub billing_job_id: Option<Uuid>,
    pub capability: Option<String>,
    pub provider_id: Option<String>,
    pub provider_model_id: Option<Uuid>,
    pub model_name: Option<String>,
    pub schema_version_id: Option<Uuid>,
    pub input: Value,
    pub status: String,
    pub approval_state: String,
    pub approved_by: Option<Uuid>,
    pub external_id: Option<String>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub cost_estimate_usd_micro: Option<i64>,
    pub cost_actual_usd_micro: Option<i64>,
    pub result: Option<Value>,
    pub flow_kind: Option<String>,
    pub flow_state: Option<Value>,
    pub flow_version: i32,
    pub child_key: Option<String>,
    pub idempotency_key: Option<String>,
    pub attempts: i32,
    pub fallback_used: bool,
    pub submitted_at: Option<DateTime<Utc>>,
    pub started_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

pub const JOB_COLS: &str = "id, user_id, kind, title, parent_job_id, billing_job_id, capability, provider_id, provider_model_id, model_name, schema_version_id, input, status, approval_state, approved_by, external_id, error_code, error_message, cost_estimate_usd_micro, cost_actual_usd_micro, result, flow_kind, flow_state, flow_version, child_key, idempotency_key, attempts, fallback_used, submitted_at, started_at, completed_at, created_at, updated_at";

pub async fn get(pool: &PgPool, id: Uuid) -> Result<Option<JobRow>, sqlx::Error> {
    sqlx::query_as::<_, JobRow>(&format!(
        "SELECT {JOB_COLS} FROM jobs WHERE id = $1 AND deleted_at IS NULL"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await
}

#[derive(Debug, Clone, Default)]
pub struct JobFilter {
    pub user_id: Option<Uuid>,
    pub status: Option<String>,
    pub kind: Option<String>,
    pub parent: Option<Uuid>,
    /// `true`: yalnızca kök job'lar (flow çocukları gizli).
    pub roots_only: bool,
}

pub async fn list(
    pool: &PgPool,
    f: &JobFilter,
    limit: i64,
    offset: i64,
) -> Result<Vec<JobRow>, sqlx::Error> {
    sqlx::query_as::<_, JobRow>(&format!(
        "SELECT {JOB_COLS} FROM jobs WHERE deleted_at IS NULL AND ($1::uuid IS NULL OR user_id = $1) AND ($2::text IS NULL OR status = $2)
           AND ($3::text IS NULL OR kind = $3) AND ($4::uuid IS NULL OR parent_job_id = $4) AND (NOT $5 OR parent_job_id IS NULL)
         ORDER BY created_at DESC, id DESC LIMIT $6 OFFSET $7"
    ))
    .bind(f.user_id)
    .bind(&f.status)
    .bind(&f.kind)
    .bind(f.parent)
    .bind(f.roots_only)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct JobAssetRow {
    pub direction: String,
    pub role: String,
    pub position: i32,
    pub asset_id: Uuid,
    pub field_name: Option<String>,
}

pub async fn job_assets(pool: &PgPool, job_id: Uuid) -> Result<Vec<JobAssetRow>, sqlx::Error> {
    sqlx::query_as("SELECT direction, role, position, asset_id, field_name FROM job_assets WHERE job_id = $1 ORDER BY direction, role, position").bind(job_id).fetch_all(pool).await
}

pub async fn soft_delete(pool: &PgPool, id: Uuid) -> Result<bool, sqlx::Error> {
    Ok(
        sqlx::query("UPDATE jobs SET deleted_at = now() WHERE id = $1 AND deleted_at IS NULL")
            .bind(id)
            .execute(pool)
            .await?
            .rows_affected()
            > 0,
    )
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct EventRow {
    pub id: i64,
    pub job_id: Uuid,
    pub user_id: Uuid,
    pub from_status: Option<String>,
    pub to_status: String,
    pub detail: Value,
    pub at: DateTime<Utc>,
}

/// SSE yeniden oynatma: `after` sonrasındaki olaylar (`user = None` → tümü).
pub async fn events_after(
    pool: &PgPool,
    user: Option<Uuid>,
    after: i64,
    limit: i64,
) -> Result<Vec<EventRow>, sqlx::Error> {
    sqlx::query_as("SELECT id, job_id, user_id, from_status, to_status, detail, at FROM job_events WHERE id > $1 AND ($2::uuid IS NULL OR user_id = $2) ORDER BY id LIMIT $3").bind(after).bind(user).bind(limit).fetch_all(pool).await
}

pub async fn events_for_job(pool: &PgPool, job_id: Uuid) -> Result<Vec<EventRow>, sqlx::Error> {
    sqlx::query_as("SELECT id, job_id, user_id, from_status, to_status, detail, at FROM job_events WHERE job_id = $1 ORDER BY id").bind(job_id).fetch_all(pool).await
}

pub async fn max_event_id(pool: &PgPool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COALESCE(MAX(id),0) FROM job_events")
        .fetch_one(pool)
        .await
}

pub async fn record_attempt(
    pool: &PgPool,
    job_id: Uuid,
    attempt_no: i32,
    model_id: Option<Uuid>,
    model_name: &str,
    outcome: &str,
    detail: &str,
    cost_micro: i64,
    duration_ms: i32,
) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO job_attempts (id, job_id, attempt_no, provider_model_id, model_name, outcome, detail, cost_usd_micro, duration_ms) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)")
        .bind(ayzek_core::new_id())
        .bind(job_id)
        .bind(attempt_no)
        .bind(model_id)
        .bind(model_name)
        .bind(outcome)
        .bind(detail)
        .bind(cost_micro)
        .bind(duration_ms)
        .execute(pool)
        .await?;
    Ok(())
}
