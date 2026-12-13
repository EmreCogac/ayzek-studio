// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use crate::auth::AuthUser;
use crate::error::*;
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::Json;
use ayzek_registry::canonical;
use ayzek_registry::query::{self, ModelFilter};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use uuid::Uuid;

#[derive(Deserialize)]
pub struct ListQuery {
    pub provider: Option<String>,
    pub category: Option<String>,
    pub capability: Option<String>,
    pub tier: Option<String>,
    pub q: Option<String>,
    pub min_cost_usd_micro: Option<i64>,
    pub max_cost_usd_micro: Option<i64>,
    #[serde(default)]
    pub include_hidden: bool,
    #[serde(default)]
    pub include_coming_soon: bool,
    #[serde(default)]
    pub include_removed: bool,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

pub async fn list(
    u: AuthUser,
    State(s): State<AppState>,
    Query(q): Query<ListQuery>,
) -> ApiResult<Json<Value>> {
    u.require_scope("models:read")?;
    let mut f = ModelFilter {
        provider: q.provider,
        category: q.category,
        capability: q.capability,
        tier: q.tier,
        q: q.q,
        min_cost_usd_micro: q.min_cost_usd_micro,
        max_cost_usd_micro: q.max_cost_usd_micro,
        include_hidden: q.include_hidden,
        include_coming_soon: q.include_coming_soon,
        include_removed: q.include_removed,
    };
    if !u.is_admin() {
        f.include_hidden = false;
        f.include_removed = false;
    }
    let (limit, offset) = (
        q.limit.unwrap_or(60).clamp(1, 500),
        q.offset.unwrap_or(0).max(0),
    );
    let (items, total) = query::list_models(&s.pool, &f, limit, offset).await?;
    Ok(Json(
        json!({"items": items, "total": total, "limit": limit, "offset": offset}),
    ))
}

pub async fn facets(u: AuthUser, State(s): State<AppState>) -> ApiResult<Json<Value>> {
    u.require_scope("models:read")?;
    Ok(Json(
        serde_json::to_value(query::facets(&s.pool).await?).unwrap(),
    ))
}

/// Model + şema (UI override'ları uygulanmış) + kanonik alan eşlemesi.
pub async fn get(
    u: AuthUser,
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    u.require_scope("models:read")?;
    let m = query::get_model(&s.pool, id)
        .await?
        .ok_or_else(|| not_found("model"))?;
    if m.hidden && !u.is_admin() {
        return Err(not_found("model"));
    }
    let schema = query::current_schema(&s.pool, id).await?;
    let (form, version, map) = match schema {
        Some(sc) => {
            let ovs = s.jobs.overrides.for_model(&m.provider_id, &m.name);
            let fm = canonical::build_field_map(&sc.form_schema, &ovs);
            (
                s.ui.apply(&m.name, sc.form_schema),
                Some(sc.version),
                fm.map,
            )
        }
        None => (Value::Null, None, Default::default()),
    };
    Ok(Json(
        json!({"model": m, "form_schema": form, "schema_version": version, "field_map": map}),
    ))
}

#[derive(Deserialize, Default)]
pub struct EstimateReq {
    #[serde(default)]
    pub canonical: Map<String, Value>,
    #[serde(default)]
    pub raw: Map<String, Value>,
}

/// Canlı fiyat teklifi (UI debounce'lu çağırır).
pub async fn estimate(
    u: AuthUser,
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Json(r): Json<EstimateReq>,
) -> ApiResult<Json<Value>> {
    u.require_scope("models:read")?;
    if !s.limiter.check(&format!("est:{}", u.id), 60.0, 120.0) {
        return Err(ApiError(ayzek_core::AppError::Provider(
            ayzek_core::ProviderError::RateLimited("fiyat sorgusu sınırı".into()),
        )));
    }
    let (usd, source) =
        ayzek_jobs::create::preview_estimate(&s.jobs, id, &r.canonical, &r.raw).await?;
    Ok(Json(
        json!({"usd_micro": usd.map(|u| u.micro()), "usd": usd.map(|u| u.as_f64()), "source": source}),
    ))
}
