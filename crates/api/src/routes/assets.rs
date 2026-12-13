// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use super::Page;
use crate::auth::AuthUser;
use crate::error::*;
use crate::state::AppState;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use ayzek_core::crypto::{constant_time_eq, hmac_hex};
use ayzek_core::AppError;
use ayzek_storage::ingest::IngestError;
use ayzek_storage::{ingest_bytes, mirror_url, repo as assets, Asset, IngestOptions};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use uuid::Uuid;

#[derive(Serialize)]
pub struct AssetView {
    pub id: Uuid,
    pub kind: String,
    pub mime: String,
    pub name: String,
    pub size_bytes: i64,
    pub duration_ms: Option<i32>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub fps: Option<f64>,
    pub has_audio: Option<bool>,
    pub source: String,
    pub source_job_id: Option<Uuid>,
    pub moderation_status: String,
    pub owner_user_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub url: String,
    pub thumbnail_url: Option<String>,
}

fn sig(state: &AppState, id: Uuid, exp: i64) -> String {
    hmac_hex(
        state.jobs.storage.blobs.sign_secret(),
        &format!("asset:{id}:{exp}"),
    )
}

/// Varsayılan: uygulamanın kendi imzalı `/content` uç noktası (S3/yerel fark etmez, Range destekli).
/// `S3_PRESIGN=true` ise (S3 uç noktası tarayıcıdan erişilebilirse) imzalı doğrudan S3 URL'si.
pub async fn asset_url(state: &AppState, a: &Asset) -> String {
    if state.cfg.use_presigned_urls {
        if let Some(u) = state
            .jobs
            .storage
            .blobs
            .presigned_url(&a.storage_key, state.cfg.signed_url_ttl)
            .await
        {
            return u;
        }
    }
    let exp = (Utc::now()
        + chrono::Duration::from_std(state.cfg.signed_url_ttl).unwrap_or_default())
    .timestamp();
    format!(
        "/api/assets/{}/content?exp={exp}&sig={}",
        a.id,
        sig(state, a.id, exp)
    )
}

pub async fn views(state: &AppState, list: Vec<Asset>) -> Result<Vec<AssetView>, ApiError> {
    let thumb_ids: Vec<Uuid> = list.iter().filter_map(|a| a.thumbnail_asset_id).collect();
    let mut thumbs: HashMap<Uuid, Asset> = HashMap::new();
    if !thumb_ids.is_empty() {
        let rows: Vec<Asset> = sqlx::query_as("SELECT id, owner_user_id, kind, mime, name, size_bytes, duration_ms, width, height, fps, has_audio, sha256, storage_key, thumbnail_asset_id, source, source_job_id, moderation_status, created_at, deleted_at FROM assets WHERE id = ANY($1)")
            .bind(&thumb_ids)
            .fetch_all(&state.pool)
            .await?;
        thumbs = rows.into_iter().map(|a| (a.id, a)).collect();
    }
    let mut out = Vec::with_capacity(list.len());
    for a in list {
        let thumbnail_url = match a.thumbnail_asset_id.and_then(|t| thumbs.get(&t)) {
            Some(t) => Some(asset_url(state, t).await),
            None if a.kind == "image" => Some(asset_url(state, &a).await),
            None => None,
        };
        out.push(AssetView {
            url: asset_url(state, &a).await,
            thumbnail_url,
            id: a.id,
            kind: a.kind,
            mime: a.mime,
            name: a.name,
            size_bytes: a.size_bytes,
            duration_ms: a.duration_ms,
            width: a.width,
            height: a.height,
            fps: a.fps,
            has_audio: a.has_audio,
            source: a.source,
            source_job_id: a.source_job_id,
            moderation_status: a.moderation_status,
            owner_user_id: a.owner_user_id,
            created_at: a.created_at,
        });
    }
    Ok(out)
}

fn ingest_err(e: IngestError) -> ApiError {
    match e {
        IngestError::Db(e) => e.into(),
        IngestError::Blob(e) => ApiError(AppError::internal(e)),
        other => bad(other.to_string()),
    }
}

pub async fn upload(
    u: AuthUser,
    State(s): State<AppState>,
    mut mp: Multipart,
) -> ApiResult<(StatusCode, Json<AssetView>)> {
    u.require_scope("assets:write")?;
    let mut name = None;
    let mut data = None;
    while let Some(field) = mp
        .next_field()
        .await
        .map_err(|e| bad(format!("yükleme okunamadı: {e}")))?
    {
        match field.name() {
            Some("file") => {
                name = name.or_else(|| field.file_name().map(String::from));
                data = Some(
                    field
                        .bytes()
                        .await
                        .map_err(|e| bad(format!("dosya okunamadı: {e}")))?,
                );
            }
            Some("name") => name = Some(field.text().await.map_err(|e| bad(e.to_string()))?),
            _ => {}
        }
    }
    let data = data.ok_or_else(|| bad("'file' alanı gerekli"))?;
    let a = ingest_bytes(
        &s.jobs.storage,
        data,
        IngestOptions::upload(name.unwrap_or_else(|| "upload".into()), u.id),
    )
    .await
    .map_err(ingest_err)?;
    let v = views(&s, vec![a]).await?.remove(0);
    Ok((StatusCode::CREATED, Json(v)))
}

#[derive(Deserialize)]
pub struct ImportReq {
    pub url: String,
}

/// URL'den içe aktar: yalnızca http(s) + public IP (SSRF koruması).
pub async fn import_url(
    u: AuthUser,
    State(s): State<AppState>,
    Json(r): Json<ImportReq>,
) -> ApiResult<(StatusCode, Json<AssetView>)> {
    u.require_scope("assets:write")?;
    if !s.limiter.check(&format!("import:{}", u.id), 20.0, 20.0) {
        return Err(ApiError(AppError::Provider(
            ayzek_core::ProviderError::RateLimited("içe aktarma sınırı".into()),
        )));
    }
    let name = r
        .url
        .split('?')
        .next()
        .and_then(|p| p.rsplit('/').next())
        .filter(|n| !n.is_empty())
        .unwrap_or("import")
        .to_string();
    let a = mirror_url(&s.jobs.storage, &r.url, IngestOptions::upload(name, u.id))
        .await
        .map_err(ingest_err)?;
    let v = views(&s, vec![a]).await?.remove(0);
    Ok((StatusCode::CREATED, Json(v)))
}

#[derive(Deserialize)]
pub struct ListQ {
    pub kind: Option<String>,
    pub source: Option<String>,
    pub scope: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

pub async fn list(
    u: AuthUser,
    State(s): State<AppState>,
    Query(q): Query<ListQ>,
) -> ApiResult<Json<Value>> {
    u.require_scope("assets:read")?;
    let owner = if q.scope.as_deref() == Some("all") && u.is_admin() {
        None
    } else {
        Some(u.id)
    };
    let (limit, offset) = Page {
        limit: q.limit,
        offset: q.offset,
    }
    .get();
    let rows = assets::list(
        &s.pool,
        owner,
        q.kind.as_deref(),
        q.source.as_deref(),
        limit,
        offset,
    )
    .await?;
    Ok(Json(
        json!({"items": views(&s, rows).await?, "limit": limit, "offset": offset}),
    ))
}

pub async fn load_for(u: &AuthUser, s: &AppState, id: Uuid) -> ApiResult<Asset> {
    let a = assets::get(&s.pool, id)
        .await?
        .ok_or_else(|| not_found("dosya"))?;
    if !u.is_admin() && a.owner_user_id != Some(u.id) {
        return Err(not_found("dosya"));
    }
    Ok(a)
}

pub async fn get(
    u: AuthUser,
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<AssetView>> {
    u.require_scope("assets:read")?;
    let a = load_for(&u, &s, id).await?;
    Ok(Json(views(&s, vec![a]).await?.remove(0)))
}

/// Kalıcı silme: asset + thumbnail; başka referans kalmayan blob fiziksel silinir (ADR-0006).
pub async fn delete(
    u: AuthUser,
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    u.require_scope("assets:write")?;
    let a = load_for(&u, &s, id).await?;
    ayzek_storage::ingest::purge_asset(&s.jobs.storage, a.id)
        .await
        .map_err(ingest_err)?;
    sqlx::query("INSERT INTO audit_log (actor_user_id, action, target_type, target_id) VALUES ($1,'asset.delete','asset',$2)").bind(u.id).bind(id.to_string()).execute(&s.pool).await?;
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
pub struct SigQ {
    pub exp: i64,
    pub sig: String,
}

fn parse_range(h: &HeaderMap, len: usize) -> Option<(usize, usize)> {
    let v = h
        .get(header::RANGE)?
        .to_str()
        .ok()?
        .strip_prefix("bytes=")?;
    let (a, b) = v.split_once('-')?;
    let (start, end) = match (a.parse::<usize>().ok(), b.parse::<usize>().ok()) {
        (Some(s), Some(e)) => (s, e.min(len.saturating_sub(1))),
        (Some(s), None) => (s, len.saturating_sub(1)),
        (None, Some(n)) => (len.saturating_sub(n), len.saturating_sub(1)),
        _ => return None,
    };
    (start <= end && start < len).then_some((start, end))
}

/// İmzalı yerel içerik (S3 olmayan kurulumlar): kimlik gerektirmez, imza + süre gerektirir. Range destekler.
pub async fn content(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Query(q): Query<SigQ>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    if q.exp < Utc::now().timestamp() || !constant_time_eq(&q.sig, &sig(&s, id, q.exp)) {
        return Err(forbidden("bağlantı geçersiz veya süresi dolmuş"));
    }
    let a = assets::get(&s.pool, id)
        .await?
        .ok_or_else(|| not_found("dosya"))?;
    let data = s
        .jobs
        .storage
        .blobs
        .get(&a.storage_key)
        .await
        .map_err(|e| ApiError(AppError::internal(e)))?;
    let mut resp_headers = HeaderMap::new();
    resp_headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&a.mime)
            .unwrap_or(HeaderValue::from_static("application/octet-stream")),
    );
    resp_headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    resp_headers.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    resp_headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=300"),
    );
    if let Some((start, end)) = parse_range(&headers, data.len()) {
        resp_headers.insert(
            header::CONTENT_RANGE,
            HeaderValue::from_str(&format!("bytes {start}-{end}/{}", data.len())).unwrap(),
        );
        return Ok((
            StatusCode::PARTIAL_CONTENT,
            resp_headers,
            data.slice(start..=end),
        )
            .into_response());
    }
    Ok((StatusCode::OK, resp_headers, data).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_parsing() {
        let mk = |v: &str| {
            let mut h = HeaderMap::new();
            h.insert(header::RANGE, v.parse().unwrap());
            h
        };
        assert_eq!(parse_range(&mk("bytes=0-9"), 100), Some((0, 9)));
        assert_eq!(parse_range(&mk("bytes=90-"), 100), Some((90, 99)));
        assert_eq!(parse_range(&mk("bytes=-10"), 100), Some((90, 99)));
        assert_eq!(parse_range(&mk("bytes=0-999"), 100), Some((0, 99)));
        assert_eq!(parse_range(&mk("bytes=200-300"), 100), None);
        assert_eq!(parse_range(&HeaderMap::new(), 100), None);
    }
}
