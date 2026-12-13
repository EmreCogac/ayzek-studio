// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
mod common;
use ayzek_core::job::JobStatus;
use ayzek_core::AppError;
use ayzek_jobs::actions;
use ayzek_jobs::state::{self, Patch};
use ayzek_jobs::webhook::{handle_hook, HookOutcome};
use common::*;
use serde_json::json;
use std::time::Duration;

macro_rules! env {
    () => {
        match setup().await {
            Some(e) => e,
            None => return,
        }
    };
}

#[tokio::test]
async fn happy_path_poller_mirrors_output_and_records_cost() {
    let env = env!();
    env.mock.set_scenario(|s| s.poll_delay = 3);
    let img = env.upload("image.png").await;
    let c = env
        .create(
            "mock-i2v",
            json!({"prompt":"merhaba","image_url": img.id.to_string(), "duration": 5}),
        )
        .await
        .unwrap();
    assert_eq!(c.status, "queued");
    assert_eq!(c.estimate.unwrap().micro(), 100_000, "5 sn × 0.02");
    assert_eq!(c.estimate_source, "estimate_endpoint");
    env.drain().await;

    let job = env.job(c.job_id).await;
    assert_eq!(
        job.status, "completed",
        "{:?} {:?}",
        job.error_code, job.error_message
    );
    assert_eq!(job.cost_actual_usd_micro, Some(100_000));
    // submit'e giden girdi: asset kimliği DEĞİL sağlayıcı URL'si
    let sub = env.mock.submits();
    assert_eq!(sub.len(), 1);
    assert!(
        sub[0].input["image_url"]
            .as_str()
            .unwrap()
            .contains("/uploads/"),
        "{}",
        sub[0].input
    );
    assert_eq!(
        sub[0].webhook_url, None,
        "PUBLIC_BASE_URL yokken webhook gönderilmez"
    );
    assert_eq!(sub[0].input["duration"], 5);
    // çıktı kendi depolamamıza aynalandı
    let outs = ayzek_jobs::repo::job_assets(&env.db.pool, c.job_id)
        .await
        .unwrap()
        .into_iter()
        .filter(|a| a.direction == "output")
        .collect::<Vec<_>>();
    assert_eq!(outs.len(), 1);
    let asset = ayzek_storage::repo::get(&env.db.pool, outs[0].asset_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (asset.kind.as_str(), asset.source.as_str()),
        ("video", "job_output")
    );
    assert!(asset.duration_ms.unwrap() >= 1500 && asset.thumbnail_asset_id.is_some());
    assert!(env
        .ctx
        .storage
        .blobs
        .exists(&asset.storage_key)
        .await
        .unwrap());
    // durum geçişleri sırayla
    let st = env.statuses(c.job_id).await;
    let pos = |s: &str| {
        st.iter()
            .position(|x| x == s)
            .unwrap_or_else(|| panic!("{s} yok: {st:?}"))
    };
    assert!(
        pos("queued") < pos("preparing")
            && pos("preparing") < pos("submitting")
            && pos("submitting") < pos("submitted")
            && pos("submitted") < pos("mirroring")
            && pos("mirroring") < pos("completed")
    );
    // maliyet kayıtları: bir tahmin + bir gerçek
    let kinds: Vec<(String, i64)> = sqlx::query_as(
        "SELECT kind, amount_usd_micro FROM cost_records WHERE job_id = $1 ORDER BY id",
    )
    .bind(c.job_id)
    .fetch_all(&env.db.pool)
    .await
    .unwrap();
    assert_eq!(
        kinds,
        vec![
            ("estimate".to_string(), 100_000),
            ("actual".to_string(), 100_000)
        ]
    );
}

#[tokio::test]
async fn webhook_hint_expedites_poll_and_is_deduplicated() {
    // poller çok yavaş (60 sn): yalnızca webhook ipucu işi bitirebilir
    let env = setup_with(
        |c| {
            c.poll_initial = Duration::from_secs(60);
            c.poll_max = Duration::from_secs(60); // yoksa gecikme kurulumdaki 20 ms'ye kırpılır
        },
        Some("https://app.example"),
    )
    .await;
    let Some(env) = env else { return };
    let img = env.upload("image.png").await;
    let c = env
        .create("mock-i2v", json!({"image_url": img.id.to_string()}))
        .await
        .unwrap();
    // yalnızca prepare_submit'i çalıştır
    assert!(
        ayzek_jobs::worker::run_one(&env.ctx, "t", &["prepare_submit".into()])
            .await
            .unwrap()
    );
    let job = env.job(c.job_id).await;
    assert_eq!(job.status, "submitted");
    let hook = env.mock.submits()[0]
        .webhook_url
        .clone()
        .expect("PUBLIC_BASE_URL varken webhook gönderilir");
    assert!(hook.starts_with(&format!("https://app.example/hooks/mock/{}/", c.job_id)));
    let token = hook.rsplit('/').next().unwrap().to_string();
    // poll görevi 60 sn sonraya planlı: şimdi çalışmaz
    assert!(
        !ayzek_jobs::worker::run_one(&env.ctx, "t", &["poll".into()])
            .await
            .unwrap()
    );
    // yanlış token reddedilir
    let h = http::HeaderMap::new();
    let body = json!({"id": job.external_id, "status":"completed"}).to_string();
    assert!(matches!(
        handle_hook(&env.ctx, "mock", c.job_id, "yanlis", &h, body.as_bytes()).await,
        Err(AppError::Forbidden(_))
    ));
    // başka job'un token'ı da reddedilir
    let other = ayzek_core::crypto::hook_token(&env.ctx.hook_secret, &uuid::Uuid::now_v7());
    assert!(matches!(
        handle_hook(&env.ctx, "mock", c.job_id, &other, &h, body.as_bytes()).await,
        Err(AppError::Forbidden(_))
    ));
    assert_eq!(
        handle_hook(&env.ctx, "mock", c.job_id, &token, &h, body.as_bytes())
            .await
            .unwrap(),
        HookOutcome::Accepted
    );
    assert_eq!(
        handle_hook(&env.ctx, "mock", c.job_id, &token, &h, body.as_bytes())
            .await
            .unwrap(),
        HookOutcome::Duplicate
    );
    env.drain().await;
    assert_eq!(env.job(c.job_id).await.status, "completed");
    // bitmiş job için gelen webhook sessizce yok sayılır
    assert_eq!(
        handle_hook(&env.ctx, "mock", c.job_id, &token, &h, body.as_bytes())
            .await
            .unwrap(),
        HookOutcome::Ignored
    );
}

#[tokio::test]
async fn webhook_cannot_inject_results() {
    // payload sahte "completed + çıktı" taşısa bile sonuç yalnızca poll ile (provider) belirlenir
    let env = setup_with(
        |c| c.poll_initial = Duration::from_secs(60),
        Some("https://app.example"),
    )
    .await;
    let Some(env) = env else { return };
    env.mock.set_scenario(|s| s.poll_delay = 1000);
    let img = env.upload("image.png").await;
    let c = env
        .create("mock-i2v", json!({"image_url": img.id.to_string()}))
        .await
        .unwrap();
    ayzek_jobs::worker::run_one(&env.ctx, "t", &["prepare_submit".into()])
        .await
        .unwrap();
    let job = env.job(c.job_id).await;
    let token = env.mock.submits()[0]
        .webhook_url
        .clone()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap()
        .to_string();
    let evil = json!({"id": job.external_id, "status":"completed", "outputs":["http://169.254.169.254/latest"]}).to_string();
    handle_hook(
        &env.ctx,
        "mock",
        c.job_id,
        &token,
        &http::HeaderMap::new(),
        evil.as_bytes(),
    )
    .await
    .unwrap();
    ayzek_jobs::worker::run_one(&env.ctx, "t", &["poll".into()])
        .await
        .unwrap();
    let j = env.job(c.job_id).await;
    assert!(
        matches!(j.status.as_str(), "submitted" | "running"),
        "sağlayıcı hâlâ çalışıyor: {}",
        j.status
    );
    assert!(j.result.is_none() || j.result.as_ref().unwrap().get("outputs").is_none());
}

#[tokio::test]
async fn provider_failure_marks_failed_with_zero_cost() {
    let env = env!();
    env.mock.set_scenario(|s| {
        s.fail_models.insert("mock-t2i".into());
    });
    let c = env.create("mock-t2i", json!({"prompt":"x"})).await.unwrap();
    env.drain().await;
    let j = env.job(c.job_id).await;
    assert_eq!(j.status, "failed");
    assert_eq!(j.error_code.as_deref(), Some("provider_failed"));
    assert!(j.error_message.unwrap().contains("mock"));
    assert_eq!(
        j.cost_actual_usd_micro,
        Some(0),
        "sağlayıcı iade etti → gerçek maliyet 0"
    );
    let src: String =
        sqlx::query_scalar("SELECT source FROM cost_records WHERE job_id=$1 AND kind='actual'")
            .bind(c.job_id)
            .fetch_one(&env.db.pool)
            .await
            .unwrap();
    assert_eq!(src, "provider_refunded");
}

#[tokio::test]
async fn submit_error_fails_job_and_records_attempt() {
    let env = env!();
    env.mock.set_scenario(|s| {
        s.submit_error = Some(ayzek_core::ProviderError::Unavailable("503".into()))
    });
    let c = env.create("mock-t2i", json!({"prompt":"x"})).await.unwrap();
    env.drain().await;
    let j = env.job(c.job_id).await;
    assert_eq!(
        (j.status.as_str(), j.error_code.as_deref()),
        ("failed", Some("provider_unavailable"))
    );
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM job_attempts WHERE job_id=$1 AND outcome='provider_unavailable'",
    )
    .bind(c.job_id)
    .fetch_one(&env.db.pool)
    .await
    .unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn actual_cost_differs_from_estimate() {
    let env = env!();
    env.mock.set_scenario(|s| s.actual_cost_factor = Some(1.5));
    let c = env.create("mock-t2i", json!({"prompt":"x"})).await.unwrap();
    env.drain().await;
    let j = env.job(c.job_id).await;
    assert_eq!(j.cost_estimate_usd_micro, Some(10_000));
    assert_eq!(j.cost_actual_usd_micro, Some(15_000));
}

#[tokio::test]
async fn timeout_fails_job() {
    let env = setup_with(
        |c| {
            c.timeouts_secs.insert("text_to_image".into(), 0);
        },
        None,
    )
    .await;
    let Some(env) = env else { return };
    env.mock.set_scenario(|s| s.poll_delay = 10_000);
    let c = env.create("mock-t2i", json!({"prompt":"x"})).await.unwrap();
    env.drain().await;
    let j = env.job(c.job_id).await;
    assert_eq!(
        (j.status.as_str(), j.error_code.as_deref()),
        ("failed", Some("timeout"))
    );
}

#[tokio::test]
async fn transient_poll_errors_are_retried() {
    let env = env!();
    env.mock
        .set_scenario(|s| s.poll_error = Some(ayzek_core::ProviderError::Unavailable("ağ".into())));
    let c = env.create("mock-t2i", json!({"prompt":"x"})).await.unwrap();
    for _ in 0..30 {
        ayzek_jobs::worker::run_one(&env.ctx, "t", &[])
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(!env.job(c.job_id).await.status.is_empty());
    assert!(
        !matches!(
            env.job(c.job_id).await.status.as_str(),
            "failed" | "completed"
        ),
        "geçici hata job'u düşürmemeli"
    );
    env.mock.set_scenario(|s| s.poll_error = None);
    env.drain().await;
    assert_eq!(env.job(c.job_id).await.status, "completed");
}

#[tokio::test]
async fn cancel_running_job_ignores_late_result() {
    let env = env!();
    env.mock.set_scenario(|s| s.poll_delay = 2);
    let c = env.create("mock-t2i", json!({"prompt":"x"})).await.unwrap();
    ayzek_jobs::worker::run_one(&env.ctx, "t", &["prepare_submit".into()])
        .await
        .unwrap();
    actions::cancel_job(&env.ctx, c.job_id, env.user)
        .await
        .unwrap();
    env.drain().await;
    let j = env.job(c.job_id).await;
    assert_eq!(j.status, "cancelled");
    let outs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM job_assets WHERE job_id=$1 AND direction='output'",
    )
    .bind(c.job_id)
    .fetch_one(&env.db.pool)
    .await
    .unwrap();
    assert_eq!(outs, 0, "iptal sonrası gelen sonuç yok sayılır");
    assert!(
        matches!(
            actions::cancel_job(&env.ctx, c.job_id, env.user).await,
            Err(AppError::Conflict(_))
        ),
        "terminal job tekrar iptal edilemez"
    );
}

#[tokio::test]
async fn approval_threshold_holds_job_until_approved() {
    let env = env!();
    let mut s = ayzek_costs::load_org_settings(&env.db.pool).await.unwrap();
    s.approval_threshold_usd_micro = Some(50_000);
    ayzek_costs::save_org_settings(&env.db.pool, &s)
        .await
        .unwrap();
    let img = env.upload("image.png").await;
    let c = env
        .create(
            "mock-i2v",
            json!({"image_url": img.id.to_string(), "duration": 5}),
        )
        .await
        .unwrap();
    assert_eq!(c.status, "awaiting_approval");
    assert!(c.approval_reason.unwrap().contains("onay eşiğini"));
    env.drain().await;
    assert_eq!(env.job(c.job_id).await.status, "awaiting_approval");
    assert!(
        env.mock.submits().is_empty(),
        "onaysız job sağlayıcıya gitmez"
    );
    actions::decide_approval(&env.ctx, c.job_id, env.user, true)
        .await
        .unwrap();
    env.drain().await;
    let j = env.job(c.job_id).await;
    assert_eq!(
        (j.status.as_str(), j.approval_state.as_str(), j.approved_by),
        ("completed", "approved", Some(env.user))
    );
    // reddedilen
    let c2 = env
        .create(
            "mock-i2v",
            json!({"image_url": img.id.to_string(), "duration": 5}),
        )
        .await
        .unwrap();
    actions::decide_approval(&env.ctx, c2.job_id, env.user, false)
        .await
        .unwrap();
    let j2 = env.job(c2.job_id).await;
    assert_eq!(
        (j2.status.as_str(), j2.error_code.as_deref()),
        ("cancelled", Some("approval_rejected"))
    );
    assert!(matches!(
        actions::decide_approval(&env.ctx, c2.job_id, env.user, true).await,
        Err(AppError::Conflict(_))
    ));
    let audit: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action IN ('job.approve','job.reject')",
    )
    .fetch_one(&env.db.pool)
    .await
    .unwrap();
    assert_eq!(audit, 2);
}

#[tokio::test]
async fn budget_block_rejects_without_creating_a_job() {
    let env = env!();
    ayzek_costs::budget::create(
        &env.db.pool,
        &ayzek_costs::budget::NewBudget {
            scope: ayzek_costs::BudgetScope::Global,
            scope_key: String::new(),
            period: ayzek_costs::BudgetPeriod::Daily,
            limit_usd_micro: 15_000,
            mode: ayzek_costs::BudgetMode::Block,
        },
    )
    .await
    .unwrap();
    let a = env.create("mock-t2i", json!({"prompt":"1"})).await.unwrap(); // 10_000 ≤ 15_000
    assert_eq!(a.status, "queued");
    let b = env.create("mock-t2i", json!({"prompt":"2"})).await; // bekleyen 10_000 + 10_000 > 15_000
    assert!(matches!(b, Err(AppError::BudgetExceeded(_))), "{b:?}");
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs")
        .fetch_one(&env.db.pool)
        .await
        .unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn validation_and_asset_errors_create_nothing() {
    let env = env!();
    let e = env
        .create("mock-i2v", json!({"prompt":"görsel yok"}))
        .await
        .unwrap_err();
    assert!(
        matches!(&e, AppError::Validation(v) if v.iter().any(|m| m.contains("image_url"))),
        "{e:?}"
    );
    let e = env
        .create(
            "mock-i2v",
            json!({"image_url":"https://evil.example/x.png"}),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(e, AppError::BadRequest(m) if m.contains("URL")),
        "serbest URL kabul edilmez (SSRF)"
    );
    let e = env
        .create(
            "mock-i2v",
            json!({"image_url": uuid::Uuid::now_v7().to_string()}),
        )
        .await
        .unwrap_err();
    assert!(matches!(e, AppError::BadRequest(m) if m.contains("bulunamadı")));
    let aud = env.upload("audio.wav").await;
    let e = env
        .create("mock-i2v", json!({"image_url": aud.id.to_string()}))
        .await
        .unwrap_err();
    assert!(
        matches!(e, AppError::BadRequest(m) if m.contains("image")),
        "ses dosyası görsel alanına verilemez"
    );
    let img = env.upload("image.png").await;
    let e = env
        .create(
            "mock-i2v",
            json!({"image_url": img.id.to_string(), "duration": 99}),
        )
        .await
        .unwrap_err();
    assert!(matches!(e, AppError::Validation(_)));
    let e = env
        .create("mock-soon", json!({"prompt":"x"}))
        .await
        .unwrap_err();
    assert!(matches!(e, AppError::BadRequest(m) if m.contains("kullanılamıyor")));
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs")
        .fetch_one(&env.db.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[tokio::test]
async fn idempotency_key_returns_same_job_and_conflicts_on_different_input() {
    let env = env!();
    let m = env.model("mock-t2i").await;
    let mk = |prompt: &str| ayzek_jobs::CreateJob {
        user_id: env.user,
        model_id: m.id,
        raw: json_obj(json!({"prompt": prompt})),
        idempotency_key: Some("k-1".into()),
        ..Default::default()
    };
    let a = ayzek_jobs::create_generation(&env.ctx, mk("aynı"))
        .await
        .unwrap();
    let b = ayzek_jobs::create_generation(&env.ctx, mk("aynı"))
        .await
        .unwrap();
    assert!(!a.existing && b.existing);
    assert_eq!(a.job_id, b.job_id);
    let c = ayzek_jobs::create_generation(&env.ctx, mk("farklı")).await;
    assert!(matches!(c, Err(AppError::Conflict(_))));
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs")
        .fetch_one(&env.db.pool)
        .await
        .unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn canonical_input_maps_to_model_fields_and_provider_upload_is_cached() {
    let env = env!();
    let first = env.upload("image.png").await;
    let a = env.create_canonical("mock-i2v", json!({"prompt":"geçiş","image": first.id.to_string(), "last_frame": first.id.to_string(), "duration_s": 6.4})).await.unwrap();
    let b = env
        .create_canonical(
            "mock-i2v-legacy",
            json!({"prompt":"eski","image": first.id.to_string(), "duration_s": 3}),
        )
        .await
        .unwrap();
    env.drain().await;
    assert_eq!(env.job(a.job_id).await.status, "completed");
    assert_eq!(env.job(b.job_id).await.status, "completed");
    let subs = env.mock.submits();
    let sa = subs.iter().find(|s| s.model == "mock-i2v").unwrap();
    assert!(
        sa.input["image_url"].is_string() && sa.input["last_image"].is_string(),
        "{}",
        sa.input
    );
    assert_eq!(sa.input["duration"], 6);
    let sb = subs.iter().find(|s| s.model == "mock-i2v-legacy").unwrap();
    assert_eq!(
        sb.input["images_list"].as_array().unwrap().len(),
        1,
        "tek görsel images_list dizisine sarılır"
    );
    // aynı asset üç kez kullanıldı (image, last_frame, legacy) ama sağlayıcıya tek yükleme
    assert_eq!(env.mock.upload_count(), 1);
}

#[tokio::test]
async fn organization_setting_deletes_provider_media_after_mirroring() {
    let env = env!();
    let mut s = ayzek_costs::load_org_settings(&env.db.pool).await.unwrap();
    s.delete_provider_media = true;
    ayzek_costs::save_org_settings(&env.db.pool, &s)
        .await
        .unwrap();
    let c = env.create("mock-t2i", json!({"prompt":"x"})).await.unwrap();
    env.drain().await;
    let j = env.job(c.job_id).await;
    assert_eq!(env.mock.deleted_media(), vec![j.external_id.unwrap()]);
}

#[tokio::test]
async fn nsfw_flag_marks_output_asset_flagged() {
    let env = env!();
    env.mock.set_scenario(|s| s.flag_nsfw = true);
    let c = env.create("mock-t2i", json!({"prompt":"x"})).await.unwrap();
    env.drain().await;
    let outs = ayzek_jobs::repo::job_assets(&env.db.pool, c.job_id)
        .await
        .unwrap();
    let a = ayzek_storage::repo::get(
        &env.db.pool,
        outs.iter()
            .find(|o| o.direction == "output")
            .unwrap()
            .asset_id,
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(a.moderation_status, "flagged");
}

#[tokio::test]
async fn reconcile_fails_stuck_submitting_and_requeues_orphans() {
    let env = setup_with(|c| c.reconcile_after = Duration::from_millis(10), None).await;
    let Some(env) = env else { return };
    // A: submit'te çökmüş gibi (submitting'de takılı)
    let a = env.create("mock-t2i", json!({"prompt":"a"})).await.unwrap();
    // B: kuyruk görevi kaybolmuş queued job
    let b = env.create("mock-t2i", json!({"prompt":"b"})).await.unwrap();
    sqlx::query("DELETE FROM tasks")
        .execute(&env.db.pool)
        .await
        .unwrap();
    sqlx::query("ALTER TABLE jobs DISABLE TRIGGER jobs_updated")
        .execute(&env.db.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE jobs SET status='submitting', updated_at = now() - interval '10 minutes' WHERE id = $1").bind(a.job_id).execute(&env.db.pool).await.unwrap();
    sqlx::query("UPDATE jobs SET updated_at = now() - interval '10 minutes' WHERE id = $1")
        .bind(b.job_id)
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
    let ja = env.job(a.job_id).await;
    assert_eq!(
        (ja.status.as_str(), ja.error_code.as_deref()),
        ("failed", Some("submit_unknown"))
    );
    assert!(
        env.mock.submits().is_empty(),
        "belirsiz job otomatik yeniden gönderilmez (çift ücret riski)"
    );
    env.drain().await;
    assert_eq!(
        env.job(b.job_id).await.status,
        "completed",
        "görevsiz kalan job yeniden kuyruğa alınır"
    );
}

#[tokio::test]
async fn invalid_state_transitions_are_rejected() {
    let env = env!();
    let c = env.create("mock-t2i", json!({"prompt":"x"})).await.unwrap();
    env.drain().await;
    let r = state::transition(
        &env.db.pool,
        c.job_id,
        JobStatus::Queued,
        json!({}),
        Patch::default(),
    )
    .await;
    assert!(matches!(r, Err(state::StateError::Invalid { .. })));
    let again = state::transition(
        &env.db.pool,
        c.job_id,
        JobStatus::Completed,
        json!({}),
        Patch::default(),
    )
    .await
    .unwrap();
    assert_eq!(
        again,
        state::Transition::AlreadyThere,
        "aynı duruma geçiş idempotent"
    );
}

#[tokio::test]
async fn retry_creates_new_job_with_same_input() {
    let env = env!();
    env.mock.set_scenario(|s| {
        s.fail_models.insert("mock-t2i".into());
    });
    let c = env
        .create("mock-t2i", json!({"prompt":"tekrar"}))
        .await
        .unwrap();
    env.drain().await;
    assert_eq!(env.job(c.job_id).await.status, "failed");
    env.mock.set_scenario(|s| s.fail_models.clear());
    let r = actions::retry_job(&env.ctx, c.job_id, env.user)
        .await
        .unwrap();
    assert_ne!(r.job_id, c.job_id);
    env.drain().await;
    let j = env.job(r.job_id).await;
    assert_eq!(j.status, "completed");
    assert_eq!(j.input["raw"]["prompt"], "tekrar");
    assert!(
        matches!(
            actions::retry_job(&env.ctx, r.job_id, env.user)
                .await
                .map(|_| ()),
            Ok(())
        ),
        "tamamlanmış job da tekrarlanabilir"
    );
}

#[tokio::test]
async fn text_outputs_complete_without_assets() {
    // STT/LLM/klon gibi yalnızca metin döndüren modeller aynalama gerektirmez
    let env = env!();
    let aud = env.upload("audio.wav").await;
    let c = env
        .create("mock-whisper", json!({"audio_url": aud.id.to_string()}))
        .await
        .unwrap();
    env.drain().await;
    let j = env.job(c.job_id).await;
    assert_eq!(j.status, "completed");
    assert_eq!(j.result.unwrap()["text"], "merhaba bu bir deneme metnidir");
}

#[tokio::test]
async fn two_workers_process_tasks_without_double_submit() {
    let env = env!();
    let ids: Vec<_> = futures::future::join_all(
        (0..6).map(|i| env.create("mock-t2i", json!({"prompt": format!("p{i}")}))),
    )
    .await
    .into_iter()
    .map(|r| r.unwrap().job_id)
    .collect();
    let (a, b) = tokio::join!(
        ayzek_jobs::worker::drain(&env.ctx, Duration::from_secs(30)),
        ayzek_jobs::worker::drain(&env.ctx, Duration::from_secs(30))
    );
    a.unwrap();
    b.unwrap();
    assert_eq!(
        env.mock.submits().len(),
        6,
        "her job tam bir kez gönderilmeli"
    );
    for id in ids {
        assert_eq!(env.job(id).await.status, "completed");
    }
}

#[tokio::test]
async fn unconfigured_provider_never_touches_the_network() {
    // Anahtarsız sağlayıcı: katalog senkronu ve bakiye görevleri HİÇ istek atmamalı (ADR-0009, ADR-0000).
    use ayzek_provider_muapi::{MuapiConfig, MuapiProvider};
    use wiremock::MockServer;
    let Some(db) = ayzek_core::testkit::TestDb::new().await else {
        return;
    };
    let server = MockServer::start().await;
    let muapi = MuapiProvider::new(
        MuapiConfig {
            origin: server.uri(),
            ..Default::default()
        },
        None,
    );
    let mut reg = ayzek_core::provider::ProviderRegistry::new();
    reg.register(std::sync::Arc::new(muapi));
    let storage = ayzek_storage::StorageCtx {
        pool: db.pool.clone(),
        blobs: ayzek_storage::BlobStore::new(
            &ayzek_storage::StorageConfig::Local {
                root: tempfile::tempdir().unwrap().keep(),
            },
            secrecy::SecretString::from("s"),
        )
        .unwrap(),
        gate: std::sync::Arc::new(ayzek_storage::NoopGate),
        fetch: Default::default(),
        max_upload_bytes: 1024,
    };
    let ctx = ayzek_jobs::JobsCtx {
        pool: db.pool.clone(),
        providers: reg,
        storage,
        overrides: Default::default(),
        hook_secret: secrecy::SecretString::from("h"),
        public_base_url: None,
        cfg: Default::default(),
        extra: Default::default(),
    };
    ayzek_jobs::handlers::periodic::ensure_periodic(&ctx)
        .await
        .unwrap();
    for _ in 0..6 {
        ayzek_jobs::worker::run_one(&ctx, "t", &[]).await.unwrap();
    }
    assert!(
        server.received_requests().await.unwrap().is_empty(),
        "anahtarsız sağlayıcıya istek atıldı!"
    );
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM provider_models")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
}
