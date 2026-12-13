// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Job oluşturma: şema/kanonik eşleme/doğrulama → tahmin → bütçe/onay → tek transaction'da yazım (ADR-0007/0010).
use crate::config::JobsCtx;
use crate::queue::{self, NewTask};
use ayzek_core::provider::{Estimate, EstimateSource};
use ayzek_core::{AppError, AppResult, Usd};
use ayzek_costs::{CostKind, NewCost};
use ayzek_registry::canonical;
use ayzek_registry::query::{self, ModelRow};
use ayzek_registry::validate::validate_input;
use ayzek_storage::repo as assets;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use uuid::Uuid;

#[derive(Debug, Clone, Default)]
pub struct CreateJob {
    pub user_id: Uuid,
    pub model_id: Uuid,
    pub canonical: Map<String, Value>,
    pub raw: Map<String, Value>,
    pub title: Option<String>,
    pub idempotency_key: Option<String>,
    pub parent_job_id: Option<Uuid>,
    pub billing_job_id: Option<Uuid>,
    pub child_key: Option<String>,
    /// Flow çocukları: bütçe/onay ebeveyn düzeyinde yapılır.
    pub skip_budget: bool,
}

#[derive(Debug, Clone)]
pub struct CreatedJob {
    pub job_id: Uuid,
    pub status: String,
    pub estimate: Option<Usd>,
    pub estimate_source: String,
    pub warnings: Vec<String>,
    pub approval_reason: Option<String>,
    /// Idempotency-Key ile mevcut job döndü.
    pub existing: bool,
}

#[derive(Debug, Clone)]
pub struct MediaRef {
    pub field: String,
    pub position: usize,
    pub asset: assets::Asset,
}

pub struct Prepared {
    pub model: ModelRow,
    pub schema_id: Uuid,
    pub form_schema: Value,
    /// Ham girdi; medya alanları asset kimliği taşır.
    pub raw_with_assets: Map<String, Value>,
    /// Aynı girdi, medya alanları yer tutucu URL ile (doğrulama/tahmin için).
    pub placeholder: Value,
    pub media: Vec<MediaRef>,
    pub dropped: Vec<String>,
}

const MEDIA_HINTS: &[&str] = &["image", "images", "video", "videos", "audio", "audios"];

fn placeholder_url(id: &str) -> String {
    format!("https://assets.invalid/{id}")
}

fn kind_ok(hint: &str, kind: &str) -> bool {
    match hint {
        "image" | "images" => kind == "image",
        "video" | "videos" => kind == "video",
        "audio" | "audios" => kind == "audio" || kind == "video",
        _ => true,
    }
}

/// Model + şema + kanonik eşleme + medya çözümleme. `lenient`: tahmin önizlemesi için eksik varlıklar hata sayılmaz.
pub async fn prepare_input(
    ctx: &JobsCtx,
    model_id: Uuid,
    canonical_in: &Map<String, Value>,
    raw_in: &Map<String, Value>,
    lenient: bool,
) -> AppResult<Prepared> {
    let model = query::get_model(&ctx.pool, model_id)
        .await
        .map_err(AppError::internal)?
        .ok_or_else(|| AppError::NotFound("model".into()))?;
    if model.coming_soon || model.removed_at.is_some() || !model.enabled_upstream || model.hidden {
        return Err(AppError::BadRequest(
            "model kullanılamıyor (gizli, kaldırılmış veya yakında)".into(),
        ));
    }
    let schema = query::current_schema(&ctx.pool, model.id)
        .await
        .map_err(AppError::internal)?
        .ok_or_else(|| AppError::BadRequest("modelin şeması henüz senkronize edilmedi".into()))?;
    let ovs = ctx.overrides.for_model(&model.provider_id, &model.name);
    let map = canonical::build_field_map(&schema.form_schema, &ovs);
    let mapped = canonical::to_raw(&schema.form_schema, &map, canonical_in, raw_in);
    let mut raw: Map<String, Value> = mapped.raw.as_object().cloned().unwrap_or_default();

    // medya alanlarını bul
    let props = schema
        .form_schema
        .get("properties")
        .and_then(|p| p.as_object())
        .cloned()
        .unwrap_or_default();
    let mut media = Vec::new();
    let mut placeholder = raw.clone();
    for (name, def) in &props {
        let hint = def.get("x-field").and_then(|h| h.as_str()).unwrap_or("");
        if !MEDIA_HINTS.contains(&hint) {
            continue;
        }
        let Some(val) = raw.get(name).cloned() else {
            continue;
        };
        let items: Vec<Value> = match &val {
            Value::Array(a) => a.clone(),
            Value::Null => vec![],
            v => vec![v.clone()],
        };
        let mut ph: Vec<Value> = Vec::new();
        for (pos, it) in items.iter().enumerate() {
            let s = it.as_str().ok_or_else(|| {
                AppError::BadRequest(format!("{name}: metin (asset kimliği) bekleniyor"))
            })?;
            let id = Uuid::parse_str(s).map_err(|_| {
                AppError::BadRequest(format!("{name}: URL/geçersiz değer kabul edilmez; önce dosyayı yükleyip asset kimliğini verin"))
            })?;
            match assets::get(&ctx.pool, id)
                .await
                .map_err(AppError::internal)?
            {
                Some(a) => {
                    if a.moderation_status == "blocked" {
                        return Err(AppError::BadRequest(format!(
                            "{name}: içerik moderasyon tarafından engellendi"
                        )));
                    }
                    if !kind_ok(hint, &a.kind) {
                        return Err(AppError::BadRequest(format!(
                            "{name}: {} türünde dosya bekleniyor, {} verildi",
                            hint.trim_end_matches('s'),
                            a.kind
                        )));
                    }
                    media.push(MediaRef {
                        field: name.clone(),
                        position: pos,
                        asset: a,
                    });
                }
                None if lenient => {}
                None => {
                    return Err(AppError::BadRequest(format!(
                        "{name}: asset bulunamadı ({id})"
                    )))
                }
            }
            ph.push(json!(placeholder_url(s)));
        }
        placeholder.insert(
            name.clone(),
            if val.is_array() {
                Value::Array(ph)
            } else {
                ph.into_iter().next().unwrap_or(Value::Null)
            },
        );
    }
    raw.retain(|_, v| !v.is_null());
    Ok(Prepared {
        model,
        schema_id: schema.id,
        form_schema: schema.form_schema,
        raw_with_assets: raw,
        placeholder: Value::Object(placeholder),
        media,
        dropped: mapped.dropped,
    })
}

/// Sağlayıcı tahmini → yoksa katalog listesi maliyeti.
pub async fn estimate_for(ctx: &JobsCtx, model: &ModelRow, input: &Value) -> Option<Estimate> {
    if model.estimate_supported {
        if let Some(p) = ctx.providers.get(&model.provider_id) {
            match p.estimate_cost(&model.name, input).await {
                Ok(e) => return Some(e),
                Err(e) => {
                    tracing::warn!(model = %model.name, error = %e, "estimate_cost başarısız; liste maliyetine düşülüyor")
                }
            }
        }
    }
    model.list_cost_usd_micro.map(|c| Estimate {
        usd: Usd(c),
        source: EstimateSource::StaticList,
    })
}

fn source_str(s: EstimateSource) -> &'static str {
    match s {
        EstimateSource::EstimateEndpoint => "estimate_endpoint",
        EstimateSource::StaticList => "static_list",
    }
}

/// UI fiyat önizlemesi: doğrulama yapmaz; eksik varlıklara toleranslı.
pub async fn preview_estimate(
    ctx: &JobsCtx,
    model_id: Uuid,
    canonical_in: &Map<String, Value>,
    raw_in: &Map<String, Value>,
) -> AppResult<(Option<Usd>, String)> {
    let p = prepare_input(ctx, model_id, canonical_in, raw_in, true).await?;
    Ok(match estimate_for(ctx, &p.model, &p.placeholder).await {
        Some(e) => (Some(e.usd), source_str(e.source).to_string()),
        None => (None, "none".into()),
    })
}

pub async fn create_generation(ctx: &JobsCtx, c: CreateJob) -> AppResult<CreatedJob> {
    let p = prepare_input(ctx, c.model_id, &c.canonical, &c.raw, false).await?;
    if let Err(errs) = validate_input(&p.form_schema, &p.placeholder) {
        return Err(AppError::Validation(errs));
    }
    let provider = ctx.providers.get(&p.model.provider_id).ok_or_else(|| {
        AppError::BadRequest(format!("sağlayıcı kayıtlı değil: {}", p.model.provider_id))
    })?;
    let _ = provider; // varlığı doğrulandı
    let hash = ayzek_registry::jsonutil::hash_json(
        &json!({"model": p.model.id, "raw": p.raw_with_assets, "canonical": c.canonical}),
    );

    let est = estimate_for(ctx, &p.model, &p.placeholder).await;
    let capability = p.model.capabilities.first().cloned();
    let threshold = ayzek_costs::load_org_settings(&ctx.pool)
        .await
        .map_err(AppError::internal)?
        .approval_threshold_usd_micro;

    let mut tx = ctx.pool.begin().await.map_err(AppError::internal)?;
    sqlx::query("SELECT pg_advisory_xact_lock(7001)")
        .execute(&mut *tx)
        .await
        .map_err(AppError::internal)?;

    // idempotency
    if let Some(key) = &c.idempotency_key {
        let ex: Option<(Uuid, String, Option<String>)> = sqlx::query_as("SELECT id, status, input->>'_hash' FROM jobs WHERE user_id = $1 AND idempotency_key = $2").bind(c.user_id).bind(key).fetch_optional(&mut *tx).await.map_err(AppError::internal)?;
        if let Some((id, status, h)) = ex {
            return if h.as_deref() == Some(hash.as_str()) {
                Ok(CreatedJob {
                    job_id: id,
                    status,
                    estimate: est.map(|e| e.usd),
                    estimate_source: est
                        .map(|e| source_str(e.source).to_string())
                        .unwrap_or_default(),
                    warnings: vec![],
                    approval_reason: None,
                    existing: true,
                })
            } else {
                Err(AppError::Conflict(
                    "Idempotency-Key farklı bir istekle daha önce kullanıldı".into(),
                ))
            };
        }
    }

    let mut warnings = Vec::new();
    let mut approval_reason: Option<String> = None;
    if !c.skip_budget {
        match est {
            Some(e) => {
                let d = ayzek_costs::evaluate(
                    &ctx.pool,
                    &ayzek_costs::BudgetInput {
                        user_id: c.user_id,
                        provider_id: p.model.provider_id.clone(),
                        model_name: p.model.name.clone(),
                        estimate: e.usd,
                        now: chrono::Utc::now(),
                        approval_threshold: threshold,
                    },
                )
                .await
                .map_err(AppError::internal)?;
                match d {
                    ayzek_costs::BudgetDecision::Block { reason } => {
                        return Err(AppError::BudgetExceeded(reason))
                    }
                    ayzek_costs::BudgetDecision::NeedsApproval { reason } => {
                        approval_reason = Some(reason)
                    }
                    ayzek_costs::BudgetDecision::Allow { warnings: w } => warnings = w,
                }
            }
            None => approval_reason = Some("maliyet tahmini alınamadı; onay gerekli".into()),
        }
    }

    let status = if approval_reason.is_some() {
        "awaiting_approval"
    } else {
        "queued"
    };
    let approval_state = if approval_reason.is_some() {
        "pending"
    } else {
        "none"
    };
    let job_id = ayzek_core::new_id();
    let media_summary: Vec<Value> = p
        .media
        .iter()
        .map(|m| json!({"field": m.field, "position": m.position, "asset_id": m.asset.id}))
        .collect();
    let input = json!({"canonical": c.canonical, "raw": p.raw_with_assets, "media": media_summary, "dropped": p.dropped, "warnings": warnings, "approval_reason": approval_reason, "_hash": hash});
    let title = c.title.clone().unwrap_or_else(|| {
        p.raw_with_assets
            .get("prompt")
            .or_else(|| c.canonical.get("prompt"))
            .and_then(|v| v.as_str())
            .map(|s| s.chars().take(80).collect())
            .unwrap_or_else(|| p.model.display_name.clone())
    });
    sqlx::query(
        "INSERT INTO jobs (id, user_id, kind, title, parent_job_id, billing_job_id, capability, provider_id, provider_model_id, model_name, schema_version_id, input, status, approval_state,
            cost_estimate_usd_micro, child_key, idempotency_key)
         VALUES ($1,$2,'generation',$3,$4,COALESCE($5,$1),$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16)",
    )
    .bind(job_id)
    .bind(c.user_id)
    .bind(&title)
    .bind(c.parent_job_id)
    .bind(c.billing_job_id)
    .bind(&capability)
    .bind(&p.model.provider_id)
    .bind(p.model.id)
    .bind(&p.model.name)
    .bind(p.schema_id)
    .bind(&input)
    .bind(status)
    .bind(approval_state)
    .bind(est.map(|e| e.usd.micro()))
    .bind(&c.child_key)
    .bind(&c.idempotency_key)
    .execute(&mut *tx)
    .await
    .map_err(|e| match &e {
        sqlx::Error::Database(d) if d.constraint() == Some("jobs_child_uq") => AppError::Conflict("aynı flow adımı zaten oluşturulmuş".into()),
        _ => AppError::internal(e),
    })?;
    for m in &p.media {
        sqlx::query("INSERT INTO job_assets (job_id, direction, role, position, asset_id, field_name) VALUES ($1,'input',$2,$3,$4,$2) ON CONFLICT DO NOTHING")
            .bind(job_id)
            .bind(&m.field)
            .bind(m.position as i32)
            .bind(m.asset.id)
            .execute(&mut *tx)
            .await
            .map_err(AppError::internal)?;
    }
    if let Some(e) = est {
        ayzek_costs::insert_record(
            &mut *tx,
            &NewCost {
                job_id: Some(job_id),
                user_id: Some(c.user_id),
                provider_id: Some(p.model.provider_id.clone()),
                model_name: Some(p.model.name.clone()),
                capability: capability.clone(),
                kind: CostKind::Estimate,
                amount: e.usd,
                source: source_str(e.source).into(),
                meta: json!({}),
            },
        )
        .await
        .map_err(AppError::internal)?;
    }
    sqlx::query("INSERT INTO job_events (job_id, user_id, from_status, to_status, detail) VALUES ($1,$2,NULL,$3,$4)")
        .bind(job_id)
        .bind(c.user_id)
        .bind(status)
        .bind(json!({"created": true, "warnings": warnings, "approval_reason": approval_reason}))
        .execute(&mut *tx)
        .await
        .map_err(AppError::internal)?;
    if status == "queued" {
        queue::enqueue(&mut *tx, NewTask::now("prepare_submit", Some(job_id)))
            .await
            .map_err(AppError::internal)?;
    }
    tx.commit().await.map_err(AppError::internal)?;
    metrics::counter!("jobs_total", "status" => status.to_string()).increment(1);
    Ok(CreatedJob {
        job_id,
        status: status.into(),
        estimate: est.map(|e| e.usd),
        estimate_source: est
            .map(|e| source_str(e.source).to_string())
            .unwrap_or_else(|| "none".into()),
        warnings,
        approval_reason,
        existing: false,
    })
}

/// Medya alanı → asset kimlikleri (job girdisinden; handler'lar için).
pub fn media_fields(input: &Value) -> HashMap<String, Vec<(usize, Uuid)>> {
    let mut out: HashMap<String, Vec<(usize, Uuid)>> = HashMap::new();
    if let Some(a) = input.get("media").and_then(|m| m.as_array()) {
        for m in a {
            if let (Some(f), Some(pos), Some(id)) = (
                m.get("field").and_then(|x| x.as_str()),
                m.get("position").and_then(|x| x.as_u64()),
                m.get("asset_id")
                    .and_then(|x| x.as_str())
                    .and_then(|s| Uuid::parse_str(s).ok()),
            ) {
                out.entry(f.to_string())
                    .or_default()
                    .push((pos as usize, id));
            }
        }
    }
    out
}
