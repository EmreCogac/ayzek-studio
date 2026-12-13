// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Render job'u (kind=`render`): yerel ffmpeg; sağlayıcı/maliyet yok. Sonuç `assets(edit_render)` olarak düşer, sahne olarak yeniden kullanılabilir.
use super::project::{self, ProjectDoc};
use crate::config::JobsCtx;
use crate::handlers::{fail_job, HResult, Outcome};
use crate::queue::{self, NewTask, Task};
use crate::repo;
use crate::state::{self, Patch};
use ayzek_core::job::JobStatus;
use ayzek_core::{AppError, AppResult};
use ayzek_storage::{ingest_bytes, repo as assets, IngestOptions};
use serde_json::json;
use std::collections::HashMap;
use std::path::PathBuf;
use uuid::Uuid;

fn ext_for(mime: &str) -> &'static str {
    match mime {
        "video/mp4" => "mp4",
        "video/quicktime" => "mov",
        "video/webm" => "webm",
        "video/x-matroska" => "mkv",
        "audio/mpeg" => "mp3",
        "audio/x-wav" => "wav",
        "audio/ogg" => "ogg",
        "audio/m4a" | "audio/x-m4a" => "m4a",
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/webp" => "webp",
        _ => "bin",
    }
}

/// Render işini oluşturur (kuyruğa alır). `profile`: `preview` (480p) | `final`.
pub async fn start_render(
    ctx: &JobsCtx,
    user_id: Uuid,
    project_id: Uuid,
    profile: &str,
) -> AppResult<Uuid> {
    if !matches!(profile, "preview" | "final") {
        return Err(AppError::BadRequest(
            "profil 'preview' veya 'final' olmalı".into(),
        ));
    }
    let doc = project::load(&ctx.pool, project_id).await?;
    if doc.scenes.is_empty() {
        return Err(AppError::BadRequest("projede sahne yok".into()));
    }
    doc.validate()?;
    for id in doc.asset_ids() {
        if assets::get(&ctx.pool, id)
            .await
            .map_err(AppError::internal)?
            .is_none()
        {
            return Err(AppError::BadRequest(format!(
                "projedeki bir dosya silinmiş: {id}"
            )));
        }
    }
    let job_id = ayzek_core::new_id();
    let mut tx = ctx.pool.begin().await.map_err(AppError::internal)?;
    sqlx::query("INSERT INTO jobs (id, user_id, kind, title, billing_job_id, input, status, capability) VALUES ($1,$2,'render',$3,$1,$4,'queued','edit_render')")
        .bind(job_id)
        .bind(user_id)
        .bind(format!("Render: {} ({profile})", doc.name))
        .bind(json!({"project_id": project_id, "profile": profile, "snapshot": doc}))
        .execute(&mut *tx)
        .await
        .map_err(AppError::internal)?;
    for (i, a) in doc.asset_ids().into_iter().enumerate() {
        sqlx::query("INSERT INTO job_assets (job_id, direction, role, position, asset_id) VALUES ($1,'input','scene',$2,$3) ON CONFLICT DO NOTHING").bind(job_id).bind(i as i32).bind(a).execute(&mut *tx).await.map_err(AppError::internal)?;
    }
    sqlx::query("INSERT INTO edit_renders (id, project_id, job_id, profile, settings_snapshot) VALUES ($1,$2,$3,$4,$5)").bind(ayzek_core::new_id()).bind(project_id).bind(job_id).bind(profile).bind(json!(doc)).execute(&mut *tx).await.map_err(AppError::internal)?;
    sqlx::query("UPDATE edit_projects SET status = 'rendering' WHERE id = $1")
        .bind(project_id)
        .execute(&mut *tx)
        .await
        .map_err(AppError::internal)?;
    sqlx::query("INSERT INTO job_events (job_id, user_id, from_status, to_status, detail) VALUES ($1,$2,NULL,'queued',$3)").bind(job_id).bind(user_id).bind(json!({"render": profile})).execute(&mut *tx).await.map_err(AppError::internal)?;
    queue::enqueue(&mut *tx, NewTask::now("render", Some(job_id)))
        .await
        .map_err(AppError::internal)?;
    tx.commit().await.map_err(AppError::internal)?;
    Ok(job_id)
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
    match job.status.as_str() {
        "queued" => {
            state::transition(
                &ctx.pool,
                job_id,
                JobStatus::Running,
                json!({}),
                Patch::default(),
            )
            .await
            .map_err(|e| e.to_string())?;
        }
        "running" => {} // lease kaybı sonrası yeniden başlatma
        _ => return Ok(Outcome::Done),
    }
    let project_id: Option<Uuid> = job
        .input
        .get("project_id")
        .and_then(|p| p.as_str())
        .and_then(|s| Uuid::parse_str(s).ok());
    let profile = job
        .input
        .get("profile")
        .and_then(|p| p.as_str())
        .unwrap_or("final")
        .to_string();
    let doc: ProjectDoc = match job
        .input
        .get("snapshot")
        .cloned()
        .map(serde_json::from_value)
    {
        Some(Ok(d)) => d,
        _ => {
            fail_job(
                ctx,
                job_id,
                "invalid_input",
                "proje anlık görüntüsü okunamadı",
            )
            .await;
            return Ok(Outcome::Done);
        }
    };
    let result = do_render(ctx, job_id, job.user_id, &doc, &profile).await;
    match result {
        Ok((asset, info)) => {
            sqlx::query("INSERT INTO job_assets (job_id, direction, role, position, asset_id) VALUES ($1,'output','output',0,$2) ON CONFLICT DO NOTHING").bind(job_id).bind(asset.id).execute(&ctx.pool).await.map_err(|e| e.to_string())?;
            sqlx::query("UPDATE edit_renders SET output_asset_id = $2 WHERE job_id = $1")
                .bind(job_id)
                .bind(asset.id)
                .execute(&ctx.pool)
                .await
                .map_err(|e| e.to_string())?;
            if let Some(p) = project_id {
                sqlx::query("UPDATE edit_projects SET status = 'ready' WHERE id = $1")
                    .bind(p)
                    .execute(&ctx.pool)
                    .await
                    .map_err(|e| e.to_string())?;
            }
            let _ = state::transition(&ctx.pool, job_id, JobStatus::Completed, json!({"output": asset.id, "progress": 1.0}), Patch { result: Some(json!({"duration_ms": info.duration_ms, "width": info.width, "height": info.height})), ..Default::default() }).await;
        }
        Err((code, msg)) => {
            if let Some(p) = project_id {
                let _ = sqlx::query("UPDATE edit_projects SET status = 'draft' WHERE id = $1")
                    .bind(p)
                    .execute(&ctx.pool)
                    .await;
            }
            fail_job(ctx, job_id, &code, &msg).await;
        }
    }
    Ok(Outcome::Done)
}

async fn do_render(
    ctx: &JobsCtx,
    job_id: Uuid,
    user_id: Uuid,
    doc: &ProjectDoc,
    profile: &str,
) -> Result<(assets::Asset, ayzek_media::render::RenderOutput), (String, String)> {
    let err = |c: &str, m: String| (c.to_string(), m);
    let tmp = tempfile::tempdir().map_err(|e| err("render_failed", e.to_string()))?;
    let work = tmp.path().join("work");
    tokio::fs::create_dir_all(&work)
        .await
        .map_err(|e| err("render_failed", e.to_string()))?;
    // kaynakları yerel dosyalara indir
    let mut paths: HashMap<Uuid, PathBuf> = HashMap::new();
    for id in doc.asset_ids() {
        if paths.contains_key(&id) {
            continue;
        }
        let a = assets::get(&ctx.pool, id)
            .await
            .map_err(|e| err("render_failed", e.to_string()))?
            .ok_or_else(|| err("asset_missing", format!("dosya silinmiş: {id}")))?;
        let data = ctx
            .storage
            .blobs
            .get(&a.storage_key)
            .await
            .map_err(|e| err("render_failed", format!("depolama: {e}")))?;
        let p = tmp.path().join(format!("{id}.{}", ext_for(&a.mime)));
        tokio::fs::write(&p, &data)
            .await
            .map_err(|e| err("render_failed", e.to_string()))?;
        paths.insert(id, p);
    }
    let spec = doc.to_render_spec(profile == "preview", &|id| {
        paths.get(&id).cloned().unwrap_or_default()
    });
    let out = tmp.path().join("out.mp4");

    // ilerleme: senkron geri çağrı → kanal → DB olayı (en çok %5'lik adımlarla)
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<f64>();
    let pool = ctx.pool.clone();
    let fwd = tokio::spawn(async move {
        let mut last = -1.0;
        while let Some(p) = rx.recv().await {
            if p - last >= 0.05 || p >= 1.0 {
                last = p;
                let _ = state::emit_progress(&pool, job_id, p, "render").await;
            }
        }
    });
    let res = ayzek_media::render::render(&spec, &work, &out, &move |p| {
        let _ = tx.send(p);
    })
    .await;
    let _ = fwd.await;
    let info = res.map_err(|e| match e {
        ayzek_media::MediaError::Invalid(m) => err("invalid_input", m),
        other => err("render_failed", other.to_string()),
    })?;
    let data = tokio::fs::read(&out)
        .await
        .map_err(|e| err("render_failed", e.to_string()))?;
    let asset = ingest_bytes(
        &ctx.storage,
        bytes::Bytes::from(data),
        IngestOptions {
            name: format!("{}-{profile}.mp4", doc.name),
            source: "edit_render",
            owner_user_id: Some(user_id),
            source_job_id: Some(job_id),
            make_thumbnail: true,
        },
    )
    .await
    .map_err(|e| err("render_failed", format!("çıktı kaydedilemedi: {e}")))?;
    Ok((asset, info))
}
