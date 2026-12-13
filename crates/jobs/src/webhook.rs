// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Webhook işleme (ADR-0005): token doğrula → dedupe → yalnızca poll'u öne çek. Gövdeye güvenilmez.
use crate::config::JobsCtx;
use crate::queue;
use crate::repo;
use ayzek_core::crypto::verify_hook_token;
use ayzek_core::AppError;
use uuid::Uuid;

#[derive(Debug, PartialEq, Eq)]
pub enum HookOutcome {
    Accepted,
    Duplicate,
    /// Job zaten bitti/yok: sessizce kabul (sağlayıcı yeniden denemesin).
    Ignored,
}

pub async fn handle_hook(
    ctx: &JobsCtx,
    provider_id: &str,
    job_id: Uuid,
    token: &str,
    headers: &http::HeaderMap,
    body: &[u8],
) -> Result<HookOutcome, AppError> {
    if !verify_hook_token(&ctx.hook_secret, &job_id, token) {
        return Err(AppError::Forbidden("webhook token geçersiz".into()));
    }
    let Some(job) = repo::get(&ctx.pool, job_id)
        .await
        .map_err(AppError::internal)?
    else {
        return Ok(HookOutcome::Ignored);
    };
    if job.provider_id.as_deref() != Some(provider_id) {
        return Err(AppError::Forbidden("sağlayıcı uyuşmuyor".into()));
    }
    if matches!(job.status.as_str(), "completed" | "failed" | "cancelled") {
        return Ok(HookOutcome::Ignored);
    }
    // ipucu çözümlenemese bile poll'u öne çekmek zararsızdır
    if let Some(p) = ctx.providers.get(provider_id) {
        if let Ok(hint) = p.parse_webhook(headers, body) {
            if let (Some(h), Some(ext)) = (hint.external_id.as_ref(), job.external_id.as_ref()) {
                if h != ext {
                    return Err(AppError::BadRequest("webhook request_id eşleşmiyor".into()));
                }
            }
        }
    }
    let hash = ayzek_core::sha256_hex(body);
    let r = sqlx::query("INSERT INTO webhook_receipts (id, provider_id, job_id, body_sha256) VALUES ($1,$2,$3,$4) ON CONFLICT (job_id, body_sha256) DO NOTHING")
        .bind(ayzek_core::new_id())
        .bind(provider_id)
        .bind(job_id)
        .bind(hash)
        .execute(&ctx.pool)
        .await
        .map_err(AppError::internal)?;
    queue::expedite_or_enqueue(&ctx.pool, "poll", job_id)
        .await
        .map_err(AppError::internal)?;
    Ok(if r.rows_affected() == 0 {
        HookOutcome::Duplicate
    } else {
        HookOutcome::Accepted
    })
}
