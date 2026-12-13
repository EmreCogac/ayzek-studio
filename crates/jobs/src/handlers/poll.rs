// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! `poll`: sağlayıcıdan durumu **her zaman** API'den doğrula (webhook yalnızca ipucu; ADR-0005).
use super::{fail_job, HResult, Outcome};
use crate::config::JobsCtx;
use crate::queue::{self, NewTask, Task};
use crate::repo;
use crate::state::{self, Patch};
use ayzek_core::job::JobStatus;
use ayzek_core::provider::{ProviderCost, ProviderPhase};
use ayzek_core::{ProviderError, Usd};
use ayzek_costs::{CostKind, NewCost};
use chrono::Utc;
use serde_json::{json, Value};

pub async fn run(ctx: &JobsCtx, task: &Task) -> HResult {
    let Some(job_id) = task.job_id else {
        return Ok(Outcome::Done);
    };
    let Some(job) = repo::get(&ctx.pool, job_id)
        .await
        .map_err(|e| e.to_string())?
    else {
        return Ok(Outcome::Done);
    };
    let status: JobStatus = job.status.parse().map_err(|e: String| e)?;
    if !matches!(status, JobStatus::Submitted | JobStatus::Running) {
        return Ok(Outcome::Done);
    }
    let (Some(pid), Some(ext)) = (job.provider_id.clone(), job.external_id.clone()) else {
        return Ok(Outcome::Done);
    };
    let Some(provider) = ctx.providers.get(&pid) else {
        fail_job(ctx, job_id, "no_provider", "sağlayıcı kayıtlı değil").await;
        return Ok(Outcome::Done);
    };
    let n = task.payload.get("n").and_then(|n| n.as_u64()).unwrap_or(0) as u32;
    let next = |n: u32| {
        Ok(Outcome::RetryAt(
            Utc::now() + chrono::Duration::from_std(ctx.cfg.poll_delay(n + 1)).unwrap_or_default(),
            Some(json!({"n": n + 1})),
        ))
    };

    // zaman aşımı (model/capability'ye göre)
    let deadline = job.submitted_at.unwrap_or(job.created_at)
        + chrono::Duration::from_std(ctx.cfg.timeout_for(job.capability.as_deref()))
            .unwrap_or_default();
    let snap = match provider.poll(&ext).await {
        Ok(s) => s,
        Err(
            e @ (ProviderError::Unavailable(_)
            | ProviderError::RateLimited(_)
            | ProviderError::Timeout(_)),
        ) => {
            tracing::warn!(%job_id, error = %e, "poll geçici hata");
            if Utc::now() > deadline {
                fail_job(ctx, job_id, "timeout", "sağlayıcı zaman aşımı").await;
                return Ok(Outcome::Done);
            }
            return next(n);
        }
        Err(e) => {
            fail_job(ctx, job_id, e.code(), &e.to_string()).await;
            return Ok(Outcome::Done);
        }
    };

    match snap.phase {
        ProviderPhase::Queued | ProviderPhase::Running => {
            if Utc::now() > deadline {
                fail_job(
                    ctx,
                    job_id,
                    "timeout",
                    &format!(
                        "sağlayıcı {} dakikada tamamlanmadı",
                        ctx.cfg.timeout_for(job.capability.as_deref()).as_secs() / 60
                    ),
                )
                .await;
                return Ok(Outcome::Done);
            }
            if snap.phase == ProviderPhase::Running && status == JobStatus::Submitted {
                let _ = state::transition(
                    &ctx.pool,
                    job_id,
                    JobStatus::Running,
                    json!({}),
                    Patch::default(),
                )
                .await;
            }
            next(n)
        }
        ProviderPhase::Completed => {
            let cost = record_cost(ctx, &job, snap.cost.as_ref(), true)
                .await
                .map_err(|e| e.to_string())?;
            if snap.outputs.is_empty() && snap.text.is_none() {
                fail_job(ctx, job_id, "no_output", "sağlayıcı çıktı döndürmedi").await;
                return Ok(Outcome::Done);
            }
            let result: Value = json!({"outputs": snap.outputs, "text": snap.text, "nsfw": snap.nsfw, "provider_cost": snap.cost.as_ref().map(|c| &c.raw)});
            match state::transition(
                &ctx.pool,
                job_id,
                JobStatus::Mirroring,
                json!({"outputs": snap.outputs.len()}),
                Patch {
                    result: Some(result),
                    cost_actual: Some(cost),
                    ..Default::default()
                },
            )
            .await
            {
                Ok(_) => {
                    queue::enqueue(&ctx.pool, NewTask::now("mirror", Some(job_id)))
                        .await
                        .map_err(|e| e.to_string())?;
                }
                Err(state::StateError::Invalid { .. }) => {}
                Err(e) => return Err(e.to_string()),
            }
            Ok(Outcome::Done)
        }
        ProviderPhase::Failed => {
            let cost = record_cost(ctx, &job, snap.cost.as_ref(), false)
                .await
                .map_err(|e| e.to_string())?;
            let msg = snap
                .error
                .unwrap_or_else(|| "sağlayıcı üretimi başarısız".into());
            let _ = state::transition(
                &ctx.pool,
                job_id,
                JobStatus::Failed,
                json!({"error": msg}),
                Patch {
                    error_code: Some("provider_failed".into()),
                    error_message: Some(msg.chars().take(2000).collect()),
                    cost_actual: Some(cost),
                    result: Some(json!({"provider_cost": snap.cost.as_ref().map(|c| &c.raw)})),
                    ..Default::default()
                },
            )
            .await;
            Ok(Outcome::Done)
        }
        ProviderPhase::Cancelled => {
            let _ = state::transition(
                &ctx.pool,
                job_id,
                JobStatus::Cancelled,
                json!({"by": "provider"}),
                Patch {
                    error_code: Some("provider_cancelled".into()),
                    ..Default::default()
                },
            )
            .await;
            Ok(Outcome::Done)
        }
    }
}

/// Gerçek maliyet kaydı (ADR-0007). Tamamlanan işte maliyet bilinmiyorsa tahmin kullanılır (kaynak işaretli).
/// Başarısız işte bilinmiyorsa 0. Sağlayıcı `refunded` derse 0.
async fn record_cost(
    ctx: &JobsCtx,
    job: &repo::JobRow,
    cost: Option<&ProviderCost>,
    completed: bool,
) -> Result<Usd, sqlx::Error> {
    let (amount, source) = match cost {
        Some(c) if c.refunded => (Usd::ZERO, "provider_refunded"),
        Some(ProviderCost {
            amount_usd: Some(a),
            ..
        }) => (*a, "result_cost"),
        _ if completed => (
            Usd(job.cost_estimate_usd_micro.unwrap_or(0)),
            "estimate_fallback",
        ),
        _ => (Usd::ZERO, "none"),
    };
    ayzek_costs::insert_record(
        &ctx.pool,
        &NewCost {
            job_id: Some(job.id),
            user_id: Some(job.user_id),
            provider_id: job.provider_id.clone(),
            model_name: job.model_name.clone(),
            capability: job.capability.clone(),
            kind: CostKind::Actual,
            amount,
            source: source.into(),
            meta: json!({"refunded": cost.map(|c| c.refunded).unwrap_or(false), "estimate_usd_micro": job.cost_estimate_usd_micro}),
        },
    )
    .await?;
    metrics::counter!("provider_cost_usd_micro_total", "provider" => job.provider_id.clone().unwrap_or_default()).increment(amount.micro().max(0) as u64);
    Ok(amount)
}
