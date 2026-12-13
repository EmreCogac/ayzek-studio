// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Periyodik görevler: katalog senkronu, sağlayıcı bakiyesi, kendini onarma (reconcile).
use super::{fail_job, HResult, Outcome};
use crate::config::JobsCtx;
use crate::queue::{self, NewTask, Task};
use ayzek_registry::{sync_provider, SyncOptions};
use chrono::Utc;
use serde_json::json;

fn later(d: std::time::Duration) -> chrono::DateTime<Utc> {
    Utc::now() + chrono::Duration::from_std(d).unwrap_or_default()
}

pub async fn sync_catalog(ctx: &JobsCtx, task: &Task) -> HResult {
    let pid = task
        .payload
        .get("provider")
        .and_then(|p| p.as_str())
        .unwrap_or_default()
        .to_string();
    let force = task
        .payload
        .get("force")
        .and_then(|f| f.as_bool())
        .unwrap_or(false);
    let Some(p) = ctx.providers.get(&pid) else {
        return Ok(Outcome::Done);
    };
    if !p.is_configured() {
        tracing::info!(provider = %pid, "sağlayıcı anahtarı yok: katalog senkronu atlandı (hiç istek atılmaz)");
        return Ok(Outcome::RetryAt(
            later(std::time::Duration::from_secs(60)),
            Some(task.payload.clone()),
        ));
    }
    match sync_provider(
        &ctx.pool,
        p.as_ref(),
        &ctx.overrides,
        &SyncOptions {
            force,
            ..Default::default()
        },
    )
    .await
    {
        Ok(r) => {
            tracing::info!(provider = %pid, ?r.added, ?r.changed, errors = r.errors.len(), "senkron tamam")
        }
        Err(e) => tracing::warn!(provider = %pid, error = %e, "katalog senkronu başarısız"),
    }
    // "şimdi senkronize et" tek seferlik görevdir; periyodik olan kendini yeniden planlar.
    if task
        .payload
        .get("once")
        .and_then(|o| o.as_bool())
        .unwrap_or(false)
    {
        return Ok(Outcome::Done);
    }
    Ok(Outcome::RetryAt(
        later(ctx.cfg.sync_interval),
        Some(json!({"provider": pid})),
    ))
}

pub async fn balance_check(ctx: &JobsCtx, task: &Task) -> HResult {
    let pid = task
        .payload
        .get("provider")
        .and_then(|p| p.as_str())
        .unwrap_or_default()
        .to_string();
    let Some(p) = ctx.providers.get(&pid) else {
        return Ok(Outcome::Done);
    };
    if !p.is_configured() {
        return Ok(Outcome::RetryAt(
            later(std::time::Duration::from_secs(60)),
            Some(task.payload.clone()),
        ));
    }
    match p.account_balance().await {
        Ok(b) => {
            let _ = ayzek_costs::record::record_balance(&ctx.pool, &pid, b.usd).await;
            let _ = sqlx::query("UPDATE providers SET last_balance_usd_micro = $2, balance_checked_at = now() WHERE id = $1").bind(&pid).bind(b.usd.map(|u| u.micro())).execute(&ctx.pool).await;
            if let (Some(usd), Ok(s)) = (b.usd, ayzek_costs::load_org_settings(&ctx.pool).await) {
                if s.low_balance_usd_micro
                    .map(|t| usd.micro() < t)
                    .unwrap_or(false)
                {
                    tracing::error!(provider = %pid, balance = %usd, "SAĞLAYICI BAKİYESİ EŞİĞİN ALTINDA");
                    metrics::counter!("provider_low_balance_total", "provider" => pid.clone())
                        .increment(1);
                }
            }
        }
        Err(e) => tracing::warn!(provider = %pid, error = %e, "bakiye alınamadı"),
    }
    Ok(Outcome::RetryAt(
        later(ctx.cfg.balance_interval),
        Some(json!({"provider": pid})),
    ))
}

/// Kendini onarma: lease'i dolmuş görevler, `submitting`'de takılanlar ve görevsiz kalmış job'lar.
pub async fn reconcile(ctx: &JobsCtx, _task: &Task) -> HResult {
    let p = &ctx.pool;
    let reaped = queue::reap(p).await.map_err(|e| e.to_string())?;
    if reaped > 0 {
        tracing::warn!(reaped, "lease'i dolan görevler geri alındı");
    }
    // 1) submit gönderildi mi bilinmiyor → güvenli yol: başarısız (çift ücreti önlemek için otomatik yeniden gönderme yok)
    let stuck: Vec<uuid::Uuid> = sqlx::query_scalar("SELECT id FROM jobs WHERE status = 'submitting' AND updated_at < now() - make_interval(secs => $1)").bind(ctx.cfg.reconcile_after.as_secs_f64()).fetch_all(p).await.map_err(|e| e.to_string())?;
    for id in stuck {
        fail_job(ctx, id, "submit_unknown", "sağlayıcıya gönderilip gönderilmediği doğrulanamadı; sağlayıcı geçmişini kontrol edip gerekirse yeniden deneyin").await;
    }
    // 2) görevsiz kalmış job'lar için görev ekle (dedupe sayesinde güvenli)
    for (status, kind, age) in [
        ("queued", "prepare_submit", 30.0),
        (
            "preparing",
            "prepare_submit",
            ctx.cfg.lease.as_secs_f64() * 2.0,
        ),
        ("submitted", "poll", 60.0),
        ("running", "poll", 60.0),
        ("mirroring", "mirror", 60.0),
    ] {
        let ids: Vec<uuid::Uuid> = sqlx::query_scalar(
            "SELECT j.id FROM jobs j WHERE j.status = $1 AND j.kind = 'generation' AND j.updated_at < now() - make_interval(secs => $2)
               AND NOT EXISTS (SELECT 1 FROM tasks t WHERE t.job_id = j.id AND t.kind = $3 AND t.state IN ('ready','running'))",
        )
        .bind(status)
        .bind(age)
        .bind(kind)
        .fetch_all(p)
        .await
        .map_err(|e| e.to_string())?;
        for id in ids {
            tracing::warn!(job_id = %id, status, kind, "görevsiz job için görev yeniden eklendi");
            queue::enqueue(p, NewTask::now(kind, Some(id)).payload(json!({"n": 0})))
                .await
                .map_err(|e| e.to_string())?;
        }
    }
    // render job'ları: görevi kaybolmuş olanları yeniden kuyruğa al
    let renders: Vec<uuid::Uuid> = sqlx::query_scalar(
        "SELECT j.id FROM jobs j WHERE j.kind = 'render' AND j.status IN ('queued','running') AND j.updated_at < now() - make_interval(secs => $1)
           AND NOT EXISTS (SELECT 1 FROM tasks t WHERE t.job_id = j.id AND t.kind = 'render' AND t.state IN ('ready','running'))",
    )
    .bind(ctx.cfg.lease.as_secs_f64() * 2.0)
    .fetch_all(p)
    .await
    .map_err(|e| e.to_string())?;
    for id in renders {
        tracing::warn!(job_id = %id, "görevsiz render job'u yeniden kuyruğa alındı");
        queue::enqueue(p, NewTask::now("render", Some(id)))
            .await
            .map_err(|e| e.to_string())?;
    }
    Ok(Outcome::RetryAt(
        later(std::time::Duration::from_secs(30)),
        None,
    ))
}

/// Worker açılışında periyodik görevleri (yoksa) ekler.
pub async fn ensure_periodic(ctx: &JobsCtx) -> Result<(), sqlx::Error> {
    queue::enqueue(
        &ctx.pool,
        NewTask::now("reconcile", None).dedupe("reconcile"),
    )
    .await?;
    for pid in ctx.providers.ids() {
        let last: Option<chrono::DateTime<Utc>> =
            sqlx::query_scalar("SELECT last_catalog_sync_at FROM providers WHERE id = $1")
                .bind(&pid)
                .fetch_optional(&ctx.pool)
                .await?
                .flatten();
        let at = last
            .map(|l| l + chrono::Duration::from_std(ctx.cfg.sync_interval).unwrap_or_default())
            .filter(|t| *t > Utc::now())
            .unwrap_or_else(Utc::now);
        queue::enqueue(
            &ctx.pool,
            NewTask::now("sync_catalog", None)
                .at(at)
                .payload(json!({"provider": pid}))
                .dedupe(format!("sync_catalog:{pid}")),
        )
        .await?;
        queue::enqueue(
            &ctx.pool,
            NewTask::now("balance_check", None)
                .payload(json!({"provider": pid}))
                .dedupe(format!("balance_check:{pid}")),
        )
        .await?;
    }
    Ok(())
}

/// Admin "şimdi senkronize et".
pub async fn sync_now(ctx: &JobsCtx, provider: &str, force: bool) -> Result<(), sqlx::Error> {
    queue::enqueue(
        &ctx.pool,
        NewTask::now("sync_catalog", None)
            .payload(json!({"provider": provider, "force": force, "once": true}))
            .dedupe(format!("sync_now:{provider}")),
    )
    .await?;
    Ok(())
}
