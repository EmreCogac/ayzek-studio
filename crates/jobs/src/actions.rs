// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Kullanıcı eylemleri: iptal, onay/ret, yeniden dene.
use crate::config::JobsCtx;
use crate::create::{create_generation, CreateJob, CreatedJob};
use crate::queue::{self, NewTask};
use crate::repo;
use crate::state::{self, Patch};
use ayzek_core::job::JobStatus;
use ayzek_core::{AppError, AppResult};
use serde_json::{json, Value};
use uuid::Uuid;

/// İptal: sağlayıcı destekliyorsa dene; her durumda job bizde `cancelled`. Sonuç gelirse yok sayılır (poll durur).
pub async fn cancel_job(ctx: &JobsCtx, job_id: Uuid, by: Uuid) -> AppResult<()> {
    let job = repo::get(&ctx.pool, job_id)
        .await
        .map_err(AppError::internal)?
        .ok_or_else(|| AppError::NotFound("job".into()))?;
    let status: JobStatus = job.status.parse().map_err(AppError::Internal)?;
    if status.is_terminal() {
        return Err(AppError::Conflict(format!("job zaten {}", job.status)));
    }
    let mut provider_cancelled = false;
    if let (Some(pid), Some(ext)) = (&job.provider_id, &job.external_id) {
        if let Some(p) = ctx.providers.get(pid) {
            if p.capabilities().cancel != ayzek_core::provider::CancelSupport::None {
                provider_cancelled = p.cancel(ext).await.is_ok();
            }
        }
    }
    state::transition(
        &ctx.pool,
        job_id,
        JobStatus::Cancelled,
        json!({"by": by, "provider_cancelled": provider_cancelled}),
        Patch { error_code: Some("cancelled_by_user".into()), result: Some(json!({"cancelled_by": by, "provider_cancelled": provider_cancelled, "cost_unknown": job.external_id.is_some() && !provider_cancelled})), ..Default::default() },
    )
    .await
    .map_err(|e| AppError::Conflict(e.to_string()))?;
    queue::cancel_for_job(&ctx.pool, job_id)
        .await
        .map_err(AppError::internal)?;
    // alt job'lar (flow) da iptal
    let children: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM jobs WHERE parent_job_id = $1 AND status NOT IN ('completed','failed','cancelled')").bind(job_id).fetch_all(&ctx.pool).await.map_err(AppError::internal)?;
    for c in children {
        let _ = Box::pin(cancel_job(ctx, c, by)).await;
    }
    Ok(())
}

/// Onay bekleyen job'u onayla/reddet. Yetki kontrolü (owner/admin) çağıranın işidir.
pub async fn decide_approval(
    ctx: &JobsCtx,
    job_id: Uuid,
    approver: Uuid,
    approve: bool,
) -> AppResult<()> {
    let job = repo::get(&ctx.pool, job_id)
        .await
        .map_err(AppError::internal)?
        .ok_or_else(|| AppError::NotFound("job".into()))?;
    if job.status != "awaiting_approval" {
        return Err(AppError::Conflict("job onay beklemiyor".into()));
    }
    if approve {
        sqlx::query("UPDATE jobs SET approval_state='approved', approved_by=$2 WHERE id=$1")
            .bind(job_id)
            .bind(approver)
            .execute(&ctx.pool)
            .await
            .map_err(AppError::internal)?;
        state::transition(
            &ctx.pool,
            job_id,
            JobStatus::Queued,
            json!({"approved_by": approver}),
            Patch::default(),
        )
        .await
        .map_err(|e| AppError::Conflict(e.to_string()))?;
        queue::enqueue(&ctx.pool, NewTask::now("prepare_submit", Some(job_id)))
            .await
            .map_err(AppError::internal)?;
    } else {
        sqlx::query("UPDATE jobs SET approval_state='rejected', approved_by=$2 WHERE id=$1")
            .bind(job_id)
            .bind(approver)
            .execute(&ctx.pool)
            .await
            .map_err(AppError::internal)?;
        state::transition(
            &ctx.pool,
            job_id,
            JobStatus::Cancelled,
            json!({"rejected_by": approver}),
            Patch {
                error_code: Some("approval_rejected".into()),
                error_message: Some("onay reddedildi".into()),
                ..Default::default()
            },
        )
        .await
        .map_err(|e| AppError::Conflict(e.to_string()))?;
    }
    sqlx::query("INSERT INTO audit_log (actor_user_id, action, target_type, target_id, meta) VALUES ($1,$2,'job',$3,'{}')").bind(approver).bind(if approve { "job.approve" } else { "job.reject" }).bind(job_id.to_string()).execute(&ctx.pool).await.map_err(AppError::internal)?;
    Ok(())
}

/// Aynı girdi ile yeni job (bütçe/onay yeniden değerlendirilir). Terminal durumdaki job'lar için.
pub async fn retry_job(ctx: &JobsCtx, job_id: Uuid, user_id: Uuid) -> AppResult<CreatedJob> {
    let job = repo::get(&ctx.pool, job_id)
        .await
        .map_err(AppError::internal)?
        .ok_or_else(|| AppError::NotFound("job".into()))?;
    if !matches!(job.status.as_str(), "failed" | "cancelled" | "completed") {
        return Err(AppError::Conflict(
            "yalnızca bitmiş job yeniden denenebilir".into(),
        ));
    }
    let model_id = job
        .provider_model_id
        .ok_or_else(|| AppError::BadRequest("job'un modeli yok".into()))?;
    let obj = |k: &str| -> serde_json::Map<String, Value> {
        job.input
            .get(k)
            .and_then(|v| v.as_object())
            .cloned()
            .unwrap_or_default()
    };
    create_generation(
        ctx,
        CreateJob {
            user_id,
            model_id,
            canonical: obj("canonical"),
            raw: obj("raw"),
            title: Some(job.title.clone()),
            ..Default::default()
        },
    )
    .await
}
