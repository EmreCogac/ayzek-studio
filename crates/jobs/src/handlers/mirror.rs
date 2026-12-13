// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! `mirror`: sağlayıcı çıktılarını kendi depolamamıza aynala (SSRF korumalı), ffprobe + thumbnail, sonra `completed`.
use super::{fail_job, HResult, Outcome};
use crate::config::JobsCtx;
use crate::queue::Task;
use crate::repo;
use crate::state::{self, Patch};
use ayzek_core::job::JobStatus;
use ayzek_storage::{mirror_url, repo as assets, IngestOptions};
use serde_json::json;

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
    if job.status != JobStatus::Mirroring.as_str() {
        return Ok(Outcome::Done);
    }
    let outputs: Vec<String> = job
        .result
        .as_ref()
        .and_then(|r| r.get("outputs"))
        .and_then(|o| o.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|u| u.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let nsfw = job
        .result
        .as_ref()
        .and_then(|r| r.get("nsfw"))
        .and_then(|n| n.as_bool())
        .unwrap_or(false);

    for (i, url) in outputs.iter().enumerate() {
        let name = format!("{}-{}", sanitize(&job.title), i + 1);
        match mirror_url(
            &ctx.storage,
            url,
            IngestOptions::job_output(name, job.user_id, job_id),
        )
        .await
        {
            Ok(asset) => {
                sqlx::query("INSERT INTO job_assets (job_id, direction, role, position, asset_id) VALUES ($1,'output','output',$2,$3) ON CONFLICT DO NOTHING")
                    .bind(job_id)
                    .bind(i as i32)
                    .bind(asset.id)
                    .execute(&ctx.pool)
                    .await
                    .map_err(|e| e.to_string())?;
                if nsfw && asset.moderation_status != "flagged" {
                    assets::set_moderation(&ctx.pool, asset.id, "flagged")
                        .await
                        .map_err(|e| e.to_string())?;
                }
            }
            Err(e) => {
                tracing::warn!(%job_id, url = %strip_query(url), error = %e, "aynalama başarısız");
                if task.attempts >= task.max_attempts {
                    fail_job(
                        ctx,
                        job_id,
                        "mirror_failed",
                        &format!("çıktı aynalanamadı: {e}"),
                    )
                    .await;
                    return Ok(Outcome::Done);
                }
                return Err(format!("aynalama: {e}"));
            }
        }
    }

    // Org ayarı: sağlayıcı medyasını sil (gizlilik)
    if let (Some(pid), Some(ext)) = (job.provider_id.as_ref(), job.external_id.as_ref()) {
        if ayzek_costs::load_org_settings(&ctx.pool)
            .await
            .map(|s| s.delete_provider_media)
            .unwrap_or(false)
        {
            if let Some(p) = ctx.providers.get(pid) {
                if let Err(e) = p.delete_media(ext).await {
                    tracing::warn!(%job_id, error = %e, "sağlayıcı medyası silinemedi");
                }
            }
        }
    }
    match state::transition(
        &ctx.pool,
        job_id,
        JobStatus::Completed,
        json!({"outputs": outputs.len()}),
        Patch::default(),
    )
    .await
    {
        Ok(_) => {
            if let Some(started) = job.submitted_at.or(Some(job.created_at)) {
                metrics::histogram!("job_duration_seconds", "capability" => job.capability.clone().unwrap_or_default()).record((chrono::Utc::now() - started).num_milliseconds() as f64 / 1000.0);
            }
        }
        Err(state::StateError::Invalid { .. }) => {}
        Err(e) => return Err(e.to_string()),
    }
    Ok(Outcome::Done)
}

fn sanitize(s: &str) -> String {
    let t: String = s
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(40)
        .collect();
    if t.is_empty() {
        "output".into()
    } else {
        t
    }
}

fn strip_query(u: &str) -> &str {
    u.split('?').next().unwrap_or(u)
}
