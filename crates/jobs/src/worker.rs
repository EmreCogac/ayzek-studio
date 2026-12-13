// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Worker döngüsü: görev al → işle → tamamla/yeniden planla/hata (ADR-0004).
use crate::config::JobsCtx;
use crate::handlers::{self, Outcome};
use crate::queue::{self, Task};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{watch, Semaphore};

/// Tek görevi işler. `true`: bir görev işlendi.
pub async fn run_one(
    ctx: &JobsCtx,
    worker_id: &str,
    kinds: &[String],
) -> Result<bool, sqlx::Error> {
    let Some(task) = queue::claim(&ctx.pool, worker_id, kinds, ctx.cfg.lease).await? else {
        return Ok(false);
    };
    handle(ctx, task).await?;
    Ok(true)
}

async fn handle(ctx: &JobsCtx, task: Task) -> Result<(), sqlx::Error> {
    let kind = task.kind.clone();
    let started = std::time::Instant::now();
    let res = handlers::dispatch(ctx, &task, &ctx.extra).await;
    metrics::histogram!("task_seconds", "kind" => kind.clone())
        .record(started.elapsed().as_secs_f64());
    match res {
        Ok(Outcome::Done) => queue::complete(&ctx.pool, task.id).await?,
        Ok(Outcome::RetryAt(at, payload)) => {
            queue::reschedule(&ctx.pool, task.id, at, payload).await?
        }
        Err(e) => {
            tracing::warn!(task = %task.id, %kind, attempts = task.attempts, error = %e, "görev hatası");
            let dead = queue::fail(&ctx.pool, &task, &e).await?;
            if dead {
                tracing::error!(task = %task.id, %kind, error = %e, "görev öldü (dead)");
                metrics::counter!("tasks_dead_total", "kind" => kind).increment(1);
            }
        }
    }
    Ok(())
}

/// Arka plan worker'ı: `concurrency` eşzamanlı görev; kapanış sinyalini dinler.
pub async fn run_worker(ctx: JobsCtx, worker_id: String, mut shutdown: watch::Receiver<bool>) {
    if let Err(e) = handlers::periodic::ensure_periodic(&ctx).await {
        tracing::error!(error = %e, "periyodik görevler eklenemedi");
    }
    let sem = Arc::new(Semaphore::new(ctx.cfg.concurrency.max(1)));
    let render_sem = Arc::new(Semaphore::new(ctx.cfg.render_concurrency.max(1)));
    let mut listener = match sqlx::postgres::PgListener::connect_with(&ctx.pool).await {
        Ok(mut l) => {
            let _ = l.listen("task_ready").await;
            Some(l)
        }
        Err(e) => {
            tracing::warn!(error = %e, "LISTEN kurulamadı; yalnızca yoklama");
            None
        }
    };
    loop {
        if *shutdown.borrow() {
            break;
        }
        let permit = match sem.clone().acquire_owned().await {
            Ok(p) => p,
            Err(_) => break,
        };
        match queue::claim(&ctx.pool, &worker_id, &[], ctx.cfg.lease).await {
            Ok(Some(task)) => {
                let ctx2 = ctx.clone();
                let rs = render_sem.clone();
                tokio::spawn(async move {
                    // render görevleri CPU/ffmpeg sınırı için ayrı semafor
                    let _r = if task.kind == "render" {
                        Some(rs.acquire_owned().await)
                    } else {
                        None
                    };
                    let hb = if task.kind == "render" || task.kind == "flow_step" {
                        let (pool, id, lease) = (ctx2.pool.clone(), task.id, ctx2.cfg.lease);
                        Some(tokio::spawn(async move {
                            loop {
                                tokio::time::sleep(lease / 3).await;
                                let _ = queue::heartbeat(&pool, id, lease).await;
                            }
                        }))
                    } else {
                        None
                    };
                    if let Err(e) = handle(&ctx2, task).await {
                        tracing::error!(error = %e, "görev durumu yazılamadı");
                    }
                    if let Some(h) = hb {
                        h.abort();
                    }
                    drop(permit);
                });
            }
            Ok(None) => {
                drop(permit);
                // bildirim, kapanış ya da 1 sn yoklama
                let wait = async {
                    match listener.as_mut() {
                        Some(l) => {
                            let _ = tokio::time::timeout(Duration::from_secs(1), l.recv()).await;
                        }
                        None => tokio::time::sleep(Duration::from_secs(1)).await,
                    }
                };
                tokio::select! { _ = wait => {}, _ = shutdown.changed() => {} }
            }
            Err(e) => {
                drop(permit);
                tracing::error!(error = %e, "kuyruk hatası");
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    }
    // devam eden görevlerin bitmesini bekle (en fazla 30 sn)
    let _ = tokio::time::timeout(
        Duration::from_secs(30),
        sem.acquire_many(ctx.cfg.concurrency.max(1) as u32),
    )
    .await;
    tracing::info!(worker = %worker_id, "worker durdu");
}

/// Testler/CLI: hazır görev kalmayana ve hiçbir job aktif olmayana dek (en fazla `timeout`) çalıştırır.
pub async fn drain(ctx: &JobsCtx, timeout: Duration) -> Result<(), sqlx::Error> {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if run_one(ctx, "drain", &[]).await? {
            continue;
        }
        let active: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs WHERE kind = 'generation' AND status IN ('queued','preparing','submitting','submitted','running','mirroring')").fetch_one(&ctx.pool).await?;
        let waiting: i64 = sqlx::query_scalar("SELECT count(*) FROM tasks WHERE state IN ('ready','running') AND kind IN ('prepare_submit','poll','mirror','flow_step','render')").fetch_one(&ctx.pool).await?;
        if (active == 0 && waiting == 0) || std::time::Instant::now() > deadline {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
}
