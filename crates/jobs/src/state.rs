// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Job durum geçişleri: tek fonksiyon; geçerlilik `JobStatus::can_transition`, olay + (flow) bildirimi aynı transaction'da.
use ayzek_core::job::JobStatus;
use ayzek_core::Usd;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum StateError {
    #[error("geçersiz durum geçişi: {from} → {to}")]
    Invalid { from: String, to: String },
    #[error("job bulunamadı")]
    NotFound,
    #[error(transparent)]
    Db(#[from] sqlx::Error),
}

#[derive(Debug, Clone, Default)]
pub struct Patch {
    pub external_id: Option<String>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub cost_actual: Option<Usd>,
    /// `jobs.result` ile birleştirilir (`||`).
    pub result: Option<Value>,
    pub mark_submitted: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Transition {
    Applied { from: JobStatus },
    AlreadyThere,
}

pub async fn transition(
    pool: &PgPool,
    job_id: Uuid,
    to: JobStatus,
    detail: Value,
    patch: Patch,
) -> Result<Transition, StateError> {
    let mut tx = pool.begin().await?;
    let row: Option<(String, Uuid, Option<Uuid>, Option<String>)> = sqlx::query_as(
        "SELECT status, user_id, parent_job_id, flow_kind FROM jobs WHERE id = $1 FOR UPDATE",
    )
    .bind(job_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((cur, user_id, parent, _)) = row else {
        return Err(StateError::NotFound);
    };
    let from: JobStatus = cur.parse().map_err(|_| StateError::Invalid {
        from: cur.clone(),
        to: to.to_string(),
    })?;
    if from == to {
        return Ok(Transition::AlreadyThere);
    }
    if !from.can_transition(to) {
        return Err(StateError::Invalid {
            from: from.to_string(),
            to: to.to_string(),
        });
    }
    sqlx::query(
        "UPDATE jobs SET status = $2,
            external_id = COALESCE($3, external_id), error_code = COALESCE($4, error_code), error_message = COALESCE($5, error_message),
            cost_actual_usd_micro = COALESCE($6, cost_actual_usd_micro),
            result = CASE WHEN $7::jsonb IS NULL THEN result ELSE COALESCE(result, '{}'::jsonb) || $7::jsonb END,
            submitted_at = CASE WHEN $8 THEN now() ELSE submitted_at END,
            started_at = CASE WHEN $2 = 'running' AND started_at IS NULL THEN now() ELSE started_at END,
            completed_at = CASE WHEN $2 IN ('completed','failed','cancelled') THEN now() ELSE completed_at END
         WHERE id = $1",
    )
    .bind(job_id)
    .bind(to.as_str())
    .bind(patch.external_id)
    .bind(patch.error_code)
    .bind(patch.error_message)
    .bind(patch.cost_actual.map(|c| c.micro()))
    .bind(patch.result)
    .bind(patch.mark_submitted)
    .execute(&mut *tx)
    .await?;
    sqlx::query("INSERT INTO job_events (job_id, user_id, from_status, to_status, detail) VALUES ($1,$2,$3,$4,$5)").bind(job_id).bind(user_id).bind(from.as_str()).bind(to.as_str()).bind(detail).execute(&mut *tx).await?;
    // flow çocuğu bittiyse ebeveyne haber ver (flow_step görevi; ADR-0015)
    if to.is_terminal() {
        if let Some(p) = parent {
            sqlx::query(
                "INSERT INTO tasks (id, kind, job_id, payload, dedupe_key, max_attempts) VALUES ($1,'flow_step',$2,$3,$4,10)
                 ON CONFLICT (dedupe_key) WHERE dedupe_key IS NOT NULL AND state IN ('ready','running') DO NOTHING",
            )
            .bind(ayzek_core::new_id())
            .bind(p)
            .bind(json!({"child": job_id}))
            .bind(format!("flow_step:{p}"))
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    metrics::counter!("jobs_total", "status" => to.as_str()).increment(1);
    Ok(Transition::Applied { from })
}

/// İlerleme gibi durum değiştirmeyen olaylar (SSE'ye düşer).
pub async fn emit_progress(
    pool: &PgPool,
    job_id: Uuid,
    progress: f64,
    note: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO job_events (job_id, user_id, from_status, to_status, detail) SELECT id, user_id, status, status, $2 FROM jobs WHERE id = $1")
        .bind(job_id)
        .bind(json!({"progress": progress, "note": note}))
        .execute(pool)
        .await?;
    Ok(())
}
