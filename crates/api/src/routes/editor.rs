// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use super::assets::{load_for, views, AssetView};
use crate::auth::AuthUser;
use crate::error::*;
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use ayzek_core::AppError;
use ayzek_jobs::editor::{actions, project, render};
use ayzek_storage::repo as assets;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

async fn project_for(u: &AuthUser, s: &AppState, id: Uuid) -> ApiResult<project::ProjectRow> {
    let p = project::row(&s.pool, id)
        .await?
        .ok_or_else(|| not_found("proje"))?;
    if !u.is_admin() && p.owner_user_id != u.id {
        return Err(not_found("proje"));
    }
    Ok(p)
}

#[derive(Deserialize)]
pub struct ListQ {
    pub scope: Option<String>,
}

pub async fn list(
    u: AuthUser,
    State(s): State<AppState>,
    Query(q): Query<ListQ>,
) -> ApiResult<Json<Value>> {
    u.require_scope("jobs:read")?;
    let owner = if q.scope.as_deref() == Some("all") && u.is_admin() {
        None
    } else {
        Some(u.id)
    };
    Ok(Json(json!(project::list(&s.pool, owner).await?)))
}

#[derive(Deserialize)]
pub struct NewProject {
    pub name: String,
}

pub async fn create(
    u: AuthUser,
    State(s): State<AppState>,
    Json(n): Json<NewProject>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    u.require_scope("jobs:write")?;
    if n.name.trim().is_empty() {
        return Err(bad("proje adı gerekli"));
    }
    Ok((
        StatusCode::CREATED,
        Json(json!(project::create(&s.pool, u.id, n.name.trim()).await?)),
    ))
}

pub async fn get(
    u: AuthUser,
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    u.require_scope("jobs:read")?;
    let p = project_for(&u, &s, id).await?;
    let doc = project::load(&s.pool, id).await?;
    let mut list = Vec::new();
    for aid in doc.asset_ids() {
        if let Some(a) = assets::get(&s.pool, aid).await? {
            if !list.iter().any(|x: &assets::Asset| x.id == a.id) {
                list.push(a);
            }
        }
    }
    let views: Vec<AssetView> = views(&s, list).await?;
    Ok(Json(json!({"project": p, "doc": doc, "assets": views})))
}

pub async fn save(
    u: AuthUser,
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Json(doc): Json<project::ProjectDoc>,
) -> ApiResult<Json<Value>> {
    u.require_scope("jobs:write")?;
    project_for(&u, &s, id).await?;
    let (uid, admin) = (u.id, u.is_admin());
    project::save(&s.pool, id, &doc, &move |a| {
        admin || a.owner_user_id == Some(uid)
    })
    .await?;
    Ok(Json(json!({"ok": true})))
}

pub async fn delete(
    u: AuthUser,
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    u.require_scope("jobs:write")?;
    project_for(&u, &s, id).await?;
    project::delete(&s.pool, id).await?;
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
pub struct RenderReq {
    #[serde(default = "final_p")]
    pub profile: String,
}
fn final_p() -> String {
    "final".into()
}

pub async fn start_render(
    u: AuthUser,
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Json(r): Json<RenderReq>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    u.require_scope("jobs:write")?;
    project_for(&u, &s, id).await?;
    if !s.limiter.check(&format!("render:{}", u.id), 10.0, 10.0) {
        return Err(ApiError(AppError::Provider(
            ayzek_core::ProviderError::RateLimited("render isteği sınırı".into()),
        )));
    }
    let job = render::start_render(&s.jobs, u.id, id, &r.profile).await?;
    Ok((StatusCode::CREATED, Json(json!({"job_id": job}))))
}

pub async fn renders(
    u: AuthUser,
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    u.require_scope("jobs:read")?;
    project_for(&u, &s, id).await?;
    let rows = project::renders(&s.pool, id).await?;
    let mut out = Vec::new();
    for r in rows {
        let status: Option<String> = sqlx::query_scalar("SELECT status FROM jobs WHERE id = $1")
            .bind(r.job_id)
            .fetch_optional(&s.pool)
            .await?;
        let asset = match r.output_asset_id {
            Some(a) => match assets::get(&s.pool, a).await? {
                Some(a) => views(&s, vec![a]).await?.into_iter().next(),
                None => None,
            },
            None => None,
        };
        out.push(json!({"id": r.id, "job_id": r.job_id, "profile": r.profile, "created_at": r.created_at, "status": status, "output": asset}));
    }
    Ok(Json(json!(out)))
}

#[derive(Deserialize, Default)]
pub struct LastFrameReq {
    pub model_id: Option<Uuid>,
}

/// "Son kareden devam et": son kare asset'i + önerilen I2V modeli + formdaki görsel alanı.
pub async fn last_frame(
    u: AuthUser,
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    body: Option<Json<LastFrameReq>>,
) -> ApiResult<Json<Value>> {
    u.require_scope("assets:write")?;
    let video = load_for(&u, &s, id).await?;
    let pre =
        actions::continue_from_last_frame(&s.jobs, u.id, &video, body.and_then(|b| b.0.model_id))
            .await?;
    let frame = views(&s, vec![pre.frame]).await?.remove(0);
    Ok(Json(
        json!({"frame": frame, "model": pre.model, "image_field": pre.image_field}),
    ))
}

#[derive(Deserialize)]
pub struct BetweenReq {
    pub first_asset_id: Uuid,
    pub last_asset_id: Uuid,
    pub prompt: Option<String>,
    pub duration_s: Option<f64>,
    pub model_id: Option<Uuid>,
}

pub async fn between_frames(
    u: AuthUser,
    State(s): State<AppState>,
    Json(r): Json<BetweenReq>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    u.require_scope("jobs:write")?;
    let first = load_for(&u, &s, r.first_asset_id).await?;
    let last = load_for(&u, &s, r.last_asset_id).await?;
    let c = actions::between_frames(
        &s.jobs,
        u.id,
        &first,
        &last,
        r.prompt,
        r.duration_s,
        r.model_id,
    )
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(
            json!({"job_id": c.job_id, "status": c.status, "estimate_usd_micro": c.estimate.map(|e| e.micro()), "warnings": c.warnings, "approval_reason": c.approval_reason}),
        ),
    ))
}

#[derive(Deserialize)]
pub struct ExtendReq {
    pub asset_id: Uuid,
    pub prompt: Option<String>,
    pub duration_s: Option<f64>,
    pub model_id: Option<Uuid>,
}

pub async fn extend(
    u: AuthUser,
    State(s): State<AppState>,
    Json(r): Json<ExtendReq>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    u.require_scope("jobs:write")?;
    let video = load_for(&u, &s, r.asset_id).await?;
    let c =
        actions::extend_video(&s.jobs, u.id, &video, r.prompt, r.duration_s, r.model_id).await?;
    Ok((
        StatusCode::CREATED,
        Json(
            json!({"job_id": c.job_id, "status": c.status, "estimate_usd_micro": c.estimate.map(|e| e.micro()), "warnings": c.warnings, "approval_reason": c.approval_reason}),
        ),
    ))
}
