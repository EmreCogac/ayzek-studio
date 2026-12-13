// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use super::assets::{views, AssetView};
use super::Page;
use crate::auth::AuthUser;
use crate::error::*;
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::IntoResponse;
use axum::Json;
use ayzek_core::AppError;
use ayzek_jobs::repo::{self, JobFilter, JobRow};
use ayzek_storage::Asset;
use futures::Stream;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::convert::Infallible;
use std::time::Duration;
use uuid::Uuid;

#[derive(Serialize)]
pub struct JobView {
    #[serde(flatten)]
    pub job: JobRow,
    pub inputs: Vec<AssetView>,
    pub outputs: Vec<AssetView>,
}

async fn attach(s: &AppState, jobs: Vec<JobRow>) -> ApiResult<Vec<JobView>> {
    let ids: Vec<Uuid> = jobs.iter().map(|j| j.id).collect();
    let rows: Vec<(Uuid, String, i32)> = sqlx::query_as("SELECT job_id, direction, position FROM job_assets WHERE job_id = ANY($1) ORDER BY direction, role, position").bind(&ids).fetch_all(&s.pool).await?;
    let assets: Vec<(Uuid, String, Asset)> = {
        let pairs: Vec<(Uuid, String, Uuid)> = sqlx::query_as("SELECT job_id, direction, asset_id FROM job_assets WHERE job_id = ANY($1) ORDER BY direction, role, position").bind(&ids).fetch_all(&s.pool).await?;
        let mut out = Vec::new();
        for (j, d, a) in pairs {
            if let Some(asset) = ayzek_storage::repo::get(&s.pool, a).await? {
                out.push((j, d, asset));
            }
        }
        out
    };
    let _ = rows;
    let mut result = Vec::new();
    for j in jobs {
        let mut ins = Vec::new();
        let mut outs = Vec::new();
        for (jid, dir, a) in &assets {
            if *jid == j.id {
                if dir == "input" {
                    ins.push(a.clone());
                } else {
                    outs.push(a.clone());
                }
            }
        }
        result.push(JobView {
            job: j,
            inputs: views(s, ins).await?,
            outputs: views(s, outs).await?,
        });
    }
    Ok(result)
}

fn access(u: &AuthUser, j: &JobRow) -> ApiResult<()> {
    if u.is_admin() || j.user_id == u.id {
        Ok(())
    } else {
        Err(not_found("job"))
    }
}

async fn load(u: &AuthUser, s: &AppState, id: Uuid) -> ApiResult<JobRow> {
    let j = repo::get(&s.pool, id)
        .await?
        .ok_or_else(|| not_found("job"))?;
    access(u, &j)?;
    Ok(j)
}

#[derive(Deserialize)]
pub struct CreateReq {
    pub model_id: Uuid,
    #[serde(default)]
    pub canonical: Map<String, Value>,
    #[serde(default)]
    pub raw: Map<String, Value>,
    pub title: Option<String>,
}

pub async fn create(
    u: AuthUser,
    State(s): State<AppState>,
    headers: HeaderMap,
    Json(r): Json<CreateReq>,
) -> ApiResult<impl IntoResponse> {
    u.require_scope("jobs:write")?;
    if !s.limiter.check(&format!("jobs:{}", u.id), 30.0, 30.0) {
        return Err(ApiError(AppError::Provider(
            ayzek_core::ProviderError::RateLimited("üretim isteği sınırı".into()),
        )));
    }
    let idem = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .map(|k| k.chars().take(200).collect::<String>());
    let c = ayzek_jobs::create_generation(
        &s.jobs,
        ayzek_jobs::CreateJob {
            user_id: u.id,
            model_id: r.model_id,
            canonical: r.canonical,
            raw: r.raw,
            title: r.title,
            idempotency_key: idem,
            ..Default::default()
        },
    )
    .await?;
    let code = if c.existing {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    Ok((
        code,
        Json(
            json!({"job_id": c.job_id, "status": c.status, "estimate_usd_micro": c.estimate.map(|e| e.micro()), "estimate_source": c.estimate_source, "warnings": c.warnings, "approval_reason": c.approval_reason, "existing": c.existing}),
        ),
    ))
}

#[derive(Deserialize)]
pub struct ListQ {
    pub status: Option<String>,
    pub scope: Option<String>,
    pub kind: Option<String>,
    pub parent: Option<Uuid>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

pub async fn list(
    u: AuthUser,
    State(s): State<AppState>,
    Query(q): Query<ListQ>,
) -> ApiResult<Json<Value>> {
    u.require_scope("jobs:read")?;
    let user_id = if q.scope.as_deref() == Some("all") && u.is_admin() {
        None
    } else {
        Some(u.id)
    };
    let (limit, offset) = Page {
        limit: q.limit,
        offset: q.offset,
    }
    .get();
    let rows = repo::list(
        &s.pool,
        &JobFilter {
            user_id,
            status: q.status,
            kind: q.kind,
            parent: q.parent,
            roots_only: q.parent.is_none(),
        },
        limit,
        offset,
    )
    .await?;
    Ok(Json(
        json!({"items": attach(&s, rows).await?, "limit": limit, "offset": offset}),
    ))
}

pub async fn get(
    u: AuthUser,
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    u.require_scope("jobs:read")?;
    let j = load(&u, &s, id).await?;
    let events = repo::events_for_job(&s.pool, id).await?;
    let view = attach(&s, vec![j]).await?.remove(0);
    Ok(Json(json!({"job": view, "events": events})))
}

pub async fn delete(
    u: AuthUser,
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    u.require_scope("jobs:write")?;
    let j = load(&u, &s, id).await?;
    if !matches!(j.status.as_str(), "completed" | "failed" | "cancelled") {
        return Err(ApiError(AppError::Conflict("önce job'u iptal edin".into())));
    }
    repo::soft_delete(&s.pool, id).await?;
    Ok(Json(json!({"ok": true})))
}

pub async fn cancel(
    u: AuthUser,
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    u.require_scope("jobs:write")?;
    load(&u, &s, id).await?;
    ayzek_jobs::actions::cancel_job(&s.jobs, id, u.id).await?;
    Ok(Json(json!({"ok": true})))
}

pub async fn retry(
    u: AuthUser,
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    u.require_scope("jobs:write")?;
    load(&u, &s, id).await?;
    let c = ayzek_jobs::actions::retry_job(&s.jobs, id, u.id).await?;
    Ok((
        StatusCode::CREATED,
        Json(
            json!({"job_id": c.job_id, "status": c.status, "estimate_usd_micro": c.estimate.map(|e| e.micro()), "warnings": c.warnings, "approval_reason": c.approval_reason}),
        ),
    ))
}

/// Onay: yalnızca owner/admin (kendi işi dahil değil — `member` onaylayamaz).
pub async fn approve(
    u: AuthUser,
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    u.require_admin()?;
    ayzek_jobs::actions::decide_approval(&s.jobs, id, u.id, true).await?;
    Ok(Json(json!({"ok": true})))
}

pub async fn reject(
    u: AuthUser,
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    u.require_admin()?;
    ayzek_jobs::actions::decide_approval(&s.jobs, id, u.id, false).await?;
    Ok(Json(json!({"ok": true})))
}

/// "Yeniden kullan": job'un girdisini güncel şemaya göre döndürür; şemada artık olmayan alanlar ayrıca listelenir.
pub async fn form_state(
    u: AuthUser,
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    u.require_scope("jobs:read")?;
    let j = load(&u, &s, id).await?;
    let model_id = j
        .provider_model_id
        .ok_or_else(|| bad("job'un modeli yok"))?;
    let schema = ayzek_registry::query::current_schema(&s.pool, model_id).await?;
    let props: Vec<String> = schema
        .as_ref()
        .and_then(|sc| sc.form_schema.get("properties"))
        .and_then(|p| p.as_object())
        .map(|o| o.keys().cloned().collect())
        .unwrap_or_default();
    let mut raw = j.input.get("raw").cloned().unwrap_or(json!({}));
    let mut dropped = Vec::new();
    if let Some(o) = raw.as_object_mut() {
        let keys: Vec<String> = o.keys().cloned().collect();
        for k in keys {
            if !props.contains(&k) {
                dropped.push(k.clone());
                o.remove(&k);
            }
        }
    }
    Ok(Json(
        json!({"model_id": model_id, "raw": raw, "canonical": j.input.get("canonical"), "dropped_fields": dropped, "schema_changed": schema.map(|sc| Some(sc.id) != j.schema_version_id).unwrap_or(false)}),
    ))
}

// ── SSE ──

pub async fn ticket(u: AuthUser, State(s): State<AppState>) -> ApiResult<Json<Value>> {
    u.require_session()?;
    Ok(Json(
        json!({"ticket": s.tickets.issue(u.id), "expires_in": 60}),
    ))
}

#[derive(Deserialize)]
pub struct StreamQ {
    pub ticket: String,
    pub last_event_id: Option<i64>,
}

/// SSE: önce `Last-Event-ID`'den itibaren kaçırılanlar (DB), sonra canlı (LISTEN/NOTIFY → broadcast).
pub async fn stream(
    State(s): State<AppState>,
    Query(q): Query<StreamQ>,
    headers: HeaderMap,
) -> ApiResult<Sse<impl Stream<Item = Result<Event, Infallible>>>> {
    let user = s
        .tickets
        .redeem(&q.ticket)
        .ok_or(ApiError(AppError::Unauthorized))?;
    let header_last = headers
        .get("last-event-id")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<i64>().ok());
    let mut last = match q.last_event_id.or(header_last) {
        Some(l) => l,
        None => repo::max_event_id(&s.pool).await?,
    };
    let mut rx = s.hub.tx.subscribe();
    let pool = s.pool.clone();
    let stream = async_stream::stream! {
        loop {
            match repo::events_after(&pool, Some(user), last, 200).await {
                Ok(evs) => {
                    for e in evs {
                        last = e.id;
                        let data = json!({"job_id": e.job_id, "from": e.from_status, "status": e.to_status, "detail": e.detail, "at": e.at});
                        yield Ok(Event::default().id(e.id.to_string()).event("job").data(data.to_string()));
                    }
                }
                Err(err) => tracing::warn!(error = %err, "SSE olayları okunamadı"),
            }
            match tokio::time::timeout(Duration::from_secs(20), rx.recv()).await {
                Ok(Ok(_)) | Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) | Err(_) => {}
                Ok(Err(tokio::sync::broadcast::error::RecvError::Closed)) => break,
            }
        }
    };
    Ok(Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15))))
}

/// Webhook (kimlik yok; URL'deki HMAC token ile korunur; ADR-0005).
pub async fn hook(
    State(s): State<AppState>,
    Path((provider, job_id, token)): Path<(String, Uuid, String)>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> ApiResult<Json<Value>> {
    let o = ayzek_jobs::webhook::handle_hook(&s.jobs, &provider, job_id, &token, &headers, &body)
        .await?;
    Ok(Json(json!({"ok": true, "result": format!("{o:?}")})))
}
