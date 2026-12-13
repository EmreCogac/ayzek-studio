// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! `prepare_submit`: asset'leri sağlayıcıya yükle → doğrula → write-ahead `submitting` → submit (ADR-0005).
use super::{fail_job, HResult, Outcome};
use crate::config::JobsCtx;
use crate::create::media_fields;
use crate::queue::{self, NewTask, Task};
use crate::repo;
use crate::state::{self, Patch};
use ayzek_core::job::JobStatus;
use ayzek_core::provider::{MediaSource, Provider, SubmitRequest};
use ayzek_core::ProviderError;
use ayzek_registry::query;
use ayzek_registry::validate::validate_input;
use ayzek_storage::repo as assets;
use chrono::Utc;
use serde_json::{json, Value};
use std::time::Instant;
use uuid::Uuid;

/// Asset → sağlayıcı URL'si (önbellekli; yoksa yükle). Limit aşımında görsel küçültülür.
pub async fn provider_url_for(
    ctx: &JobsCtx,
    provider: &dyn Provider,
    asset: &assets::Asset,
) -> Result<String, ProviderError> {
    if let Some((url, exp)) = assets::provider_url(&ctx.pool, asset.id, provider.id())
        .await
        .map_err(|e| ProviderError::Protocol(e.to_string()))?
    {
        if exp > Utc::now() + chrono::Duration::minutes(10) {
            return Ok(url);
        }
    }
    let mut data = ctx
        .storage
        .blobs
        .get(&asset.storage_key)
        .await
        .map_err(|e| ProviderError::Unavailable(format!("depolama: {e}")))?;
    let limit = match asset.kind.as_str() {
        "image" => ctx.cfg.upload_limit_image,
        "video" => ctx.cfg.upload_limit_video,
        _ => ctx.cfg.upload_limit_other,
    };
    let mut mime = asset.mime.clone();
    let mut filename = if asset.name.is_empty() {
        asset.id.to_string()
    } else {
        asset.name.clone()
    };
    if data.len() as u64 > limit {
        if asset.kind == "image" {
            let tmp =
                tempfile::tempdir().map_err(|e| ProviderError::InvalidInput(e.to_string()))?;
            let (src, out) = (tmp.path().join("in"), tmp.path().join("out.jpg"));
            tokio::fs::write(&src, &data)
                .await
                .map_err(|e| ProviderError::InvalidInput(e.to_string()))?;
            let ok = ayzek_media::thumbnail::shrink_image(&src, &out, limit)
                .await
                .map_err(|e| ProviderError::InvalidInput(e.to_string()))?;
            if !ok {
                return Err(ProviderError::InvalidInput(format!(
                    "görsel sağlayıcı sınırına ({} MB) küçültülemedi",
                    limit / 1024 / 1024
                )));
            }
            data = bytes::Bytes::from(
                tokio::fs::read(&out)
                    .await
                    .map_err(|e| ProviderError::InvalidInput(e.to_string()))?,
            );
            mime = "image/jpeg".into();
            filename = format!("{filename}.jpg");
        } else {
            return Err(ProviderError::InvalidInput(format!(
                "{} dosyası sağlayıcı yükleme sınırını aşıyor ({} MB > {} MB)",
                asset.kind,
                data.len() / 1024 / 1024,
                limit / 1024 / 1024
            )));
        }
    }
    let up = provider
        .upload(MediaSource {
            data,
            filename,
            mime,
        })
        .await?;
    let exp = up
        .expires_at
        .unwrap_or_else(|| Utc::now() + chrono::Duration::minutes(50));
    assets::put_provider_url(&ctx.pool, asset.id, provider.id(), &up.url, exp)
        .await
        .map_err(|e| ProviderError::Protocol(e.to_string()))?;
    Ok(up.url)
}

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
    if !matches!(status, JobStatus::Queued | JobStatus::Preparing) {
        return Ok(Outcome::Done);
    }
    if status == JobStatus::Queued {
        state::transition(
            &ctx.pool,
            job_id,
            JobStatus::Preparing,
            json!({}),
            Patch::default(),
        )
        .await
        .map_err(|e| e.to_string())?;
    }
    let (Some(pid), Some(model_id)) = (job.provider_id.clone(), job.provider_model_id) else {
        fail_job(
            ctx,
            job_id,
            "no_provider",
            "job'a model/sağlayıcı atanmamış",
        )
        .await;
        return Ok(Outcome::Done);
    };
    let Some(provider) = ctx.providers.get(&pid) else {
        fail_job(
            ctx,
            job_id,
            "no_provider",
            &format!("sağlayıcı kayıtlı değil: {pid}"),
        )
        .await;
        return Ok(Outcome::Done);
    };
    let Some(model) = query::get_model(&ctx.pool, model_id)
        .await
        .map_err(|e| e.to_string())?
    else {
        fail_job(ctx, job_id, "no_model", "model bulunamadı").await;
        return Ok(Outcome::Done);
    };

    // Medya alanlarını sağlayıcı URL'lerine çevir.
    let mut input: serde_json::Map<String, Value> = job
        .input
        .get("raw")
        .and_then(|r| r.as_object())
        .cloned()
        .unwrap_or_default();
    for (field, mut items) in media_fields(&job.input) {
        items.sort_by_key(|(p, _)| *p);
        let mut urls = Vec::new();
        for (_, id) in items {
            let Some(asset) = assets::get(&ctx.pool, id)
                .await
                .map_err(|e| e.to_string())?
            else {
                fail_job(
                    ctx,
                    job_id,
                    "asset_missing",
                    &format!("girdi dosyası silinmiş ({id})"),
                )
                .await;
                return Ok(Outcome::Done);
            };
            match provider_url_for(ctx, provider.as_ref(), &asset).await {
                Ok(u) => urls.push(json!(u)),
                Err(e)
                    if matches!(
                        e,
                        ProviderError::Unavailable(_)
                            | ProviderError::RateLimited(_)
                            | ProviderError::Timeout(_)
                    ) =>
                {
                    // yükleme idempotent → görevi tekrar dene (kuyruk backoff'u); son denemede job'u düşür
                    if task.attempts >= task.max_attempts {
                        fail_job(ctx, job_id, e.code(), &format!("yükleme başarısız: {e}")).await;
                        return Ok(Outcome::Done);
                    }
                    return Err(format!("yükleme: {e}"));
                }
                Err(e) => {
                    fail_job(ctx, job_id, e.code(), &format!("yükleme başarısız: {e}")).await;
                    return Ok(Outcome::Done);
                }
            }
        }
        let was_array = input.get(&field).map(|v| v.is_array()).unwrap_or(false);
        input.insert(
            field,
            if was_array {
                Value::Array(urls)
            } else {
                urls.into_iter().next().unwrap_or(Value::Null)
            },
        );
    }
    let final_input = Value::Object(input);

    // Güncel şemaya göre son doğrulama (URL'ler yerinde)
    if let Some(sid) = job.schema_version_id {
        if let Some(sch) = query::get_schema(&ctx.pool, sid)
            .await
            .map_err(|e| e.to_string())?
        {
            if let Err(errs) = validate_input(&sch.form_schema, &final_input) {
                fail_job(ctx, job_id, "invalid_input", &errs.join("; ")).await;
                return Ok(Outcome::Done);
            }
        }
    }

    // Write-ahead: submit'ten ÖNCE `submitting` (çökme penceresi için; reconcile bakar).
    match state::transition(
        &ctx.pool,
        job_id,
        JobStatus::Submitting,
        json!({}),
        Patch::default(),
    )
    .await
    {
        Ok(_) => {}
        Err(state::StateError::Invalid { .. }) => return Ok(Outcome::Done), // bu arada iptal edildi
        Err(e) => return Err(e.to_string()),
    }
    let started = Instant::now();
    let res = provider
        .submit(SubmitRequest {
            model: model.name.clone(),
            endpoint: model.endpoint.clone(),
            input: final_input,
            webhook_url: ctx.hook_url(&pid, job_id),
            idempotency_key: Some(job_id.to_string()),
        })
        .await;
    let ms = started.elapsed().as_millis() as i32;
    match res {
        Ok(ack) => {
            let _ = repo::record_attempt(
                &ctx.pool,
                job_id,
                job.attempts + 1,
                Some(model_id),
                &model.name,
                "submitted",
                "",
                0,
                ms,
            )
            .await;
            sqlx::query("UPDATE jobs SET attempts = attempts + 1 WHERE id = $1")
                .bind(job_id)
                .execute(&ctx.pool)
                .await
                .map_err(|e| e.to_string())?;
            match state::transition(
                &ctx.pool,
                job_id,
                JobStatus::Submitted,
                json!({"external_id": ack.external_id}),
                Patch {
                    external_id: Some(ack.external_id.clone()),
                    mark_submitted: true,
                    ..Default::default()
                },
            )
            .await
            {
                Ok(_) => {
                    queue::enqueue(
                        &ctx.pool,
                        NewTask::now("poll", Some(job_id))
                            .at(Utc::now()
                                + chrono::Duration::from_std(ctx.cfg.poll_delay(0))
                                    .unwrap_or_default())
                            .payload(json!({"n": 0})),
                    )
                    .await
                    .map_err(|e| e.to_string())?;
                }
                Err(state::StateError::Invalid { .. }) => {
                    // gönderim sırasında iptal edildi: sağlayıcıdaki işi sahipsiz bırakma
                    tracing::warn!(%job_id, external = %ack.external_id, "submit sırasında job iptal edilmiş; sağlayıcı sonucu yok sayılacak");
                    let _ = sqlx::query(
                        "UPDATE jobs SET external_id = $2 WHERE id = $1 AND external_id IS NULL",
                    )
                    .bind(job_id)
                    .bind(&ack.external_id)
                    .execute(&ctx.pool)
                    .await;
                }
                Err(e) => return Err(e.to_string()),
            }
        }
        Err(e) => {
            let _ = repo::record_attempt(
                &ctx.pool,
                job_id,
                job.attempts + 1,
                Some(model_id),
                &model.name,
                e.code(),
                &e.to_string(),
                0,
                ms,
            )
            .await;
            fail_job(ctx, job_id, e.code(), &e.to_string()).await;
        }
    }
    let _: Option<Uuid> = None;
    Ok(Outcome::Done)
}
