// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Faz 2 kabul testleri: sahne editörü render'ı + "son kareden devam", "iki kare arası", "uzat" (mock sağlayıcı + gerçek ffmpeg).
mod common;
use ayzek_core::AppError;
use ayzek_jobs::editor::{actions, project, render};
use ayzek_storage::repo as assets;
use common::*;
use serde_json::json;

macro_rules! env {
    () => {
        match setup().await {
            Some(e) => e,
            None => return,
        }
    };
}

fn doc(a: uuid::Uuid, b: uuid::Uuid, c: uuid::Uuid) -> project::ProjectDoc {
    serde_json::from_value(json!({
        "name": "Reklam",
        "output": {"aspect": "16:9", "fit": "pad-blur", "short_side": 720},
        "scenes": [
            {"asset_id": a, "transition": "dissolve", "transition_ms": 500},
            {"asset_id": b, "transition": "slideleft", "transition_ms": 500},
            {"asset_id": c}
        ]
    }))
    .unwrap()
}

#[tokio::test]
async fn render_job_composes_scenes_with_transitions_and_result_is_reusable() {
    let env = env!();
    // 16:9 sesli (2 sn), 9:16 SESSİZ (2 sn), 16:9 sesli (2 sn)
    let a = env.upload("video.mp4").await;
    let b = env.upload("video_silent.mp4").await;
    let p = project::create(&env.db.pool, env.user, "Reklam")
        .await
        .unwrap();
    project::save(&env.db.pool, p.id, &doc(a.id, b.id, a.id), &|_| true)
        .await
        .unwrap();
    let loaded = project::load(&env.db.pool, p.id).await.unwrap();
    assert_eq!(loaded.scenes.len(), 3);
    assert_eq!(loaded.scenes[1].transition, "slideleft");

    let job = render::start_render(&env.ctx, env.user, p.id, "final")
        .await
        .unwrap();
    env.drain().await;
    let j = env.job(job).await;
    assert_eq!(
        j.status, "completed",
        "{:?} {:?}",
        j.error_code, j.error_message
    );
    assert_eq!(j.kind, "render");
    assert_eq!(
        j.cost_actual_usd_micro, None,
        "yerel render sağlayıcı maliyeti yaratmaz"
    );
    // 6 sn − 0.5 − 0.5 = 5 sn (SPEC kabulü ±0.1)
    let outs = ayzek_jobs::repo::job_assets(&env.db.pool, job)
        .await
        .unwrap()
        .into_iter()
        .filter(|x| x.direction == "output")
        .collect::<Vec<_>>();
    assert_eq!(outs.len(), 1);
    let out = assets::get(&env.db.pool, outs[0].asset_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (out.kind.as_str(), out.source.as_str()),
        ("video", "edit_render")
    );
    let d = out.duration_ms.unwrap();
    assert!((d - 5000).abs() <= 100, "süre {d}");
    assert_eq!((out.width, out.height), (Some(1280), Some(720)));
    assert_eq!(out.has_audio, Some(true));
    assert!(out.thumbnail_asset_id.is_some());
    // proje durumu + render kaydı + ilerleme olayları
    let row = project::row(&env.db.pool, p.id).await.unwrap().unwrap();
    assert_eq!(row.status, "ready");
    let rs = project::renders(&env.db.pool, p.id).await.unwrap();
    assert_eq!(
        (rs.len(), rs[0].output_asset_id, rs[0].profile.as_str()),
        (1, Some(out.id), "final")
    );
    let evs = ayzek_jobs::repo::events_for_job(&env.db.pool, job)
        .await
        .unwrap();
    assert!(
        evs.iter().any(|e| e.detail.get("progress").is_some()),
        "ilerleme olayları yazılmalı"
    );
    // sonuç tekrar sahne olarak kullanılabilir (SPEC 7)
    let p2 = project::create(&env.db.pool, env.user, "İkinci")
        .await
        .unwrap();
    let d2: project::ProjectDoc = serde_json::from_value(json!({"name":"İkinci","scenes":[{"asset_id": out.id},{"asset_id": a.id,"transition":"none"}]})).unwrap();
    project::save(&env.db.pool, p2.id, &d2, &|_| true)
        .await
        .unwrap();
    let job2 = render::start_render(&env.ctx, env.user, p2.id, "preview")
        .await
        .unwrap();
    env.drain().await;
    let j2 = env.job(job2).await;
    assert_eq!(j2.status, "completed", "{:?}", j2.error_message);
    let o2 = ayzek_jobs::repo::job_assets(&env.db.pool, job2)
        .await
        .unwrap()
        .into_iter()
        .find(|x| x.direction == "output")
        .unwrap();
    let a2 = assets::get(&env.db.pool, o2.asset_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(a2.height, Some(480), "önizleme 480p");
    assert!(
        (a2.duration_ms.unwrap() - 7000).abs() <= 150,
        "5 + 2 sn, kesme"
    );
}

#[tokio::test]
async fn project_validation_and_access_rules() {
    let env = env!();
    let a = env.upload("video.mp4").await;
    let img = env.upload("image.png").await;
    let p = project::create(&env.db.pool, env.user, "X").await.unwrap();
    // görsel sahne olamaz
    let mut d = doc(a.id, a.id, a.id);
    d.scenes[1].asset_id = img.id;
    assert!(
        matches!(project::save(&env.db.pool, p.id, &d, &|_| true).await, Err(AppError::BadRequest(m)) if m.contains("video"))
    );
    // geçersiz geçiş / hız
    let mut d = doc(a.id, a.id, a.id);
    d.scenes[0].transition = "evil;rm".into();
    assert!(matches!(
        project::save(&env.db.pool, p.id, &d, &|_| true).await,
        Err(AppError::Validation(_))
    ));
    let mut d = doc(a.id, a.id, a.id);
    d.scenes[0].speed = 4.0;
    assert!(project::save(&env.db.pool, p.id, &d, &|_| true)
        .await
        .is_err());
    // erişilemeyen asset
    assert!(
        project::save(&env.db.pool, p.id, &doc(a.id, a.id, a.id), &|_| false)
            .await
            .is_err()
    );
    // boş projeyi render etme
    assert!(matches!(
        render::start_render(&env.ctx, env.user, p.id, "final").await,
        Err(AppError::BadRequest(_))
    ));
    assert!(render::start_render(&env.ctx, env.user, p.id, "ultra")
        .await
        .is_err());
    let saved = project::load(&env.db.pool, p.id).await.unwrap();
    assert!(
        saved.scenes.is_empty(),
        "başarısız kayıt hiçbir şeyi değiştirmemeli"
    );
}

#[tokio::test]
async fn render_fails_cleanly_when_a_source_asset_is_deleted() {
    let env = env!();
    let a = env.upload("video.mp4").await;
    let b = env.upload("video_silent.mp4").await;
    let p = project::create(&env.db.pool, env.user, "Y").await.unwrap();
    project::save(&env.db.pool, p.id, &doc(a.id, b.id, a.id), &|_| true)
        .await
        .unwrap();
    let job = render::start_render(&env.ctx, env.user, p.id, "final")
        .await
        .unwrap();
    ayzek_storage::ingest::purge_asset(&env.ctx.storage, b.id)
        .await
        .unwrap(); // iş çalışmadan sil
    env.drain().await;
    let j = env.job(job).await;
    assert_eq!(
        (j.status.as_str(), j.error_code.as_deref()),
        ("failed", Some("asset_missing"))
    );
    assert_eq!(
        project::row(&env.db.pool, p.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "draft"
    );
    // oluşturma anında silinmişse baştan reddedilir
    assert!(render::start_render(&env.ctx, env.user, p.id, "final")
        .await
        .is_err());
}

#[tokio::test]
async fn continue_from_last_frame_prefills_form_and_generation_works() {
    let env = env!();
    let video = env.upload("video.mp4").await;
    let pre = actions::continue_from_last_frame(&env.ctx, env.user, &video, None)
        .await
        .unwrap();
    assert_eq!(pre.frame.kind, "image");
    assert_eq!(pre.frame.source, "derived");
    assert!(pre.frame.width.is_some());
    let m = pre.model.expect("I2V modeli önerilmeli");
    assert_eq!(m.name, "mock-i2v");
    assert_eq!(
        pre.image_field.as_deref(),
        Some("image_url"),
        "kare, formdaki başlangıç görseli alanına konur"
    );
    // kare ile yeni üretim (form gönderimi)
    let c = env
        .create(
            "mock-i2v",
            json!({"image_url": pre.frame.id.to_string(), "prompt": "devam"}),
        )
        .await
        .unwrap();
    env.drain().await;
    assert_eq!(env.job(c.job_id).await.status, "completed");
    // görsel asset'ten son kare çıkarılamaz
    let img = env.upload("image.png").await;
    assert!(actions::extract_last_frame(&env.ctx, env.user, &img)
        .await
        .is_err());
}

#[tokio::test]
async fn between_frames_picks_a_last_frame_capable_model_only() {
    let env = env!();
    let a = env.upload("image.png").await;
    let b = ayzek_storage::ingest_bytes(
        &env.ctx.storage,
        bytes::Bytes::from(
            std::fs::read(env.mock.sample_path("image.png"))
                .unwrap()
                .into_iter()
                .chain(std::iter::empty())
                .collect::<Vec<u8>>(),
        ),
        ayzek_storage::IngestOptions::upload("b.png", env.user),
    )
    .await
    .unwrap();
    let c = actions::between_frames(
        &env.ctx,
        env.user,
        &a,
        &b,
        Some("geçiş".into()),
        Some(4.0),
        None,
    )
    .await
    .unwrap();
    env.drain().await;
    assert_eq!(env.job(c.job_id).await.status, "completed");
    let sub = env
        .mock
        .submits()
        .into_iter()
        .find(|s| s.model == "mock-i2v")
        .expect("last_frame destekli model seçilmeli (legacy değil)");
    assert!(
        sub.input["image_url"].is_string() && sub.input["last_image"].is_string(),
        "{}",
        sub.input
    );
    assert_eq!(sub.input["duration"], 4);
    // last_frame desteklemeyen modeli açıkça seçmek reddedilir
    let legacy = env.model("mock-i2v-legacy").await;
    let e = actions::between_frames(&env.ctx, env.user, &a, &b, None, None, Some(legacy.id)).await;
    assert!(matches!(e, Err(AppError::BadRequest(m)) if m.contains("last_frame")));
    // video kare olarak verilemez
    let v = env.upload("video.mp4").await;
    assert!(
        actions::between_frames(&env.ctx, env.user, &v, &b, None, None, None)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn extend_uses_video_extend_capability() {
    let env = env!();
    let v = env.upload("video.mp4").await;
    let c = actions::extend_video(
        &env.ctx,
        env.user,
        &v,
        Some("devam et".into()),
        Some(5.0),
        None,
    )
    .await
    .unwrap();
    env.drain().await;
    assert_eq!(env.job(c.job_id).await.status, "completed");
    let sub = env
        .mock
        .submits()
        .into_iter()
        .find(|s| s.model == "mock-extend")
        .expect("VideoExtend modeli");
    assert!(sub.input["video_url"]
        .as_str()
        .unwrap()
        .contains("/uploads/"));
    // görsel uzatılamaz; yetenekli model yoksa anlaşılır hata
    let img = env.upload("image.png").await;
    assert!(
        actions::extend_video(&env.ctx, env.user, &img, None, None, None)
            .await
            .is_err()
    );
    sqlx::query("UPDATE provider_models SET removed_at = now() WHERE name = 'mock-extend'")
        .execute(&env.db.pool)
        .await
        .unwrap();
    let e = actions::extend_video(&env.ctx, env.user, &v, None, None, None).await;
    assert!(matches!(e, Err(AppError::BadRequest(m)) if m.contains("video_extend")));
}

#[tokio::test]
async fn reconcile_requeues_lost_render_tasks() {
    let env = env!();
    let a = env.upload("video.mp4").await;
    let p = project::create(&env.db.pool, env.user, "Z").await.unwrap();
    project::save(
        &env.db.pool,
        p.id,
        &serde_json::from_value(json!({"name":"Z","scenes":[{"asset_id": a.id}]})).unwrap(),
        &|_| true,
    )
    .await
    .unwrap();
    let job = render::start_render(&env.ctx, env.user, p.id, "preview")
        .await
        .unwrap();
    sqlx::query("DELETE FROM tasks")
        .execute(&env.db.pool)
        .await
        .unwrap(); // görev kayboldu
    sqlx::query("ALTER TABLE jobs DISABLE TRIGGER jobs_updated")
        .execute(&env.db.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE jobs SET updated_at = now() - interval '1 hour' WHERE id = $1")
        .bind(job)
        .execute(&env.db.pool)
        .await
        .unwrap();
    sqlx::query("ALTER TABLE jobs ENABLE TRIGGER jobs_updated")
        .execute(&env.db.pool)
        .await
        .unwrap();
    ayzek_jobs::queue::enqueue(
        &env.db.pool,
        ayzek_jobs::queue::NewTask::now("reconcile", None).dedupe("reconcile"),
    )
    .await
    .unwrap();
    ayzek_jobs::worker::run_one(&env.ctx, "t", &["reconcile".into()])
        .await
        .unwrap();
    env.drain().await;
    assert_eq!(env.job(job).await.status, "completed");
}
