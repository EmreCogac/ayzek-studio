// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Üretim aksiyonları (SPEC 7): son kareden devam et, iki kare arası üret, uzat. Model **capability + özellik** ile registry'den seçilir.
use crate::config::JobsCtx;
use crate::create::{create_generation, CreateJob, CreatedJob};
use ayzek_core::{AppError, AppResult};
use ayzek_registry::canonical::build_field_map;
use ayzek_registry::query::{self, ModelRow};
use ayzek_storage::{ingest_bytes, Asset, IngestOptions};
use serde_json::{json, Map, Value};
use uuid::Uuid;

/// Videonun son karesini görsel asset olarak çıkarır (`derived`; kütüphane listesinde görünmez, forma konabilir).
pub async fn extract_last_frame(ctx: &JobsCtx, user_id: Uuid, video: &Asset) -> AppResult<Asset> {
    if video.kind != "video" {
        return Err(AppError::BadRequest(
            "son kare yalnızca videodan çıkarılır".into(),
        ));
    }
    let data = ctx
        .storage
        .blobs
        .get(&video.storage_key)
        .await
        .map_err(AppError::internal)?;
    let tmp = tempfile::tempdir().map_err(AppError::internal)?;
    let src = tmp.path().join("in.mp4");
    tokio::fs::write(&src, &data)
        .await
        .map_err(AppError::internal)?;
    let out = tmp.path().join("last.png");
    ayzek_media::frames::last_frame(&src, &out)
        .await
        .map_err(|e| AppError::BadRequest(format!("son kare çıkarılamadı: {e}")))?;
    let png = tokio::fs::read(&out).await.map_err(AppError::internal)?;
    ingest_bytes(
        &ctx.storage,
        bytes::Bytes::from(png),
        IngestOptions {
            name: format!("{}-son-kare.png", video.name),
            source: "derived",
            owner_user_id: Some(user_id),
            source_job_id: video.source_job_id,
            make_thumbnail: true,
        },
    )
    .await
    .map_err(|e| AppError::BadRequest(e.to_string()))
}

/// İstenen yeteneğe sahip modeli seçer: açık `model_id` (yetenek doğrulanır) ya da registry varsayılanı/ilk aday.
pub async fn pick_model(
    ctx: &JobsCtx,
    capability: &str,
    require_last_frame: bool,
    model_id: Option<Uuid>,
) -> AppResult<ModelRow> {
    if let Some(id) = model_id {
        let m = query::get_model(&ctx.pool, id)
            .await
            .map_err(AppError::internal)?
            .ok_or_else(|| AppError::NotFound("model".into()))?;
        if !m.capabilities.iter().any(|c| c == capability) {
            return Err(AppError::BadRequest(format!(
                "seçilen model '{capability}' yeteneğine sahip değil"
            )));
        }
        if require_last_frame && m.capability_traits.get("last_frame") != Some(&json!(true)) {
            return Err(AppError::BadRequest(
                "seçilen model bitiş karesini (last_frame) desteklemiyor".into(),
            ));
        }
        return Ok(m);
    }
    query::candidates_for(&ctx.pool, capability, require_last_frame, 1)
        .await
        .map_err(AppError::internal)?
        .into_iter()
        .next()
        .ok_or_else(|| AppError::BadRequest(format!("'{capability}'{} yeteneğine sahip kullanılabilir model yok (katalog senkronunu ve model yönetimini kontrol edin)", if require_last_frame { " + last_frame" } else { "" })))
}

/// "Son kareden devam et": çıkarılan kare + önerilen I2V modeli + formda görselin gireceği alan adı.
pub struct ContinuePrefill {
    pub frame: Asset,
    pub model: Option<ModelRow>,
    pub image_field: Option<String>,
}

pub async fn continue_from_last_frame(
    ctx: &JobsCtx,
    user_id: Uuid,
    video: &Asset,
    model_id: Option<Uuid>,
) -> AppResult<ContinuePrefill> {
    let frame = extract_last_frame(ctx, user_id, video).await?;
    let model = pick_model(ctx, "image_to_video", false, model_id)
        .await
        .ok();
    let image_field = match &model {
        Some(m) => {
            let schema = query::current_schema(&ctx.pool, m.id)
                .await
                .map_err(AppError::internal)?;
            schema.and_then(|s| {
                let ovs = ctx.overrides.for_model(&m.provider_id, &m.name);
                build_field_map(&s.form_schema, &ovs)
                    .raw_field("image")
                    .map(String::from)
            })
        }
        None => None,
    };
    Ok(ContinuePrefill {
        frame,
        model,
        image_field,
    })
}

fn canon(pairs: Vec<(&str, Value)>) -> Map<String, Value> {
    pairs
        .into_iter()
        .filter(|(_, v)| !v.is_null())
        .map(|(k, v)| (k.to_string(), v))
        .collect()
}

/// "İki kare arası üret": başlangıç + bitiş karesi → `ImageToVideo{last_frame}` modeli.
pub async fn between_frames(
    ctx: &JobsCtx,
    user_id: Uuid,
    first: &Asset,
    last: &Asset,
    prompt: Option<String>,
    duration_s: Option<f64>,
    model_id: Option<Uuid>,
) -> AppResult<CreatedJob> {
    for (n, a) in [("başlangıç", first), ("bitiş", last)] {
        if a.kind != "image" {
            return Err(AppError::BadRequest(format!("{n} karesi görsel olmalı")));
        }
    }
    let model = pick_model(ctx, "image_to_video", true, model_id).await?;
    let c = canon(vec![
        ("image", json!(first.id)),
        ("last_frame", json!(last.id)),
        ("prompt", prompt.map(Value::from).unwrap_or(Value::Null)),
        (
            "duration_s",
            duration_s.map(Value::from).unwrap_or(Value::Null),
        ),
    ]);
    create_generation(
        ctx,
        CreateJob {
            user_id,
            model_id: model.id,
            canonical: c,
            title: Some("İki kare arası".into()),
            ..Default::default()
        },
    )
    .await
}

/// "Uzat": videoyu `VideoExtend` modeliyle uzatır.
pub async fn extend_video(
    ctx: &JobsCtx,
    user_id: Uuid,
    video: &Asset,
    prompt: Option<String>,
    duration_s: Option<f64>,
    model_id: Option<Uuid>,
) -> AppResult<CreatedJob> {
    if video.kind != "video" {
        return Err(AppError::BadRequest("uzatma için video gerekli".into()));
    }
    let model = pick_model(ctx, "video_extend", false, model_id).await?;
    let c = canon(vec![
        ("video", json!(video.id)),
        ("prompt", prompt.map(Value::from).unwrap_or(Value::Null)),
        (
            "duration_s",
            duration_s.map(Value::from).unwrap_or(Value::Null),
        ),
    ]);
    create_generation(
        ctx,
        CreateJob {
            user_id,
            model_id: model.id,
            canonical: c,
            title: Some("Uzat".into()),
            ..Default::default()
        },
    )
    .await
}
