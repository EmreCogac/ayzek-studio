// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use crate::auth::AuthUser;
use crate::error::*;
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use ayzek_costs::budget::{self, NewBudget};
use ayzek_costs::report::{self, GroupBy, ReportFilter};
use ayzek_costs::OrgSettings;
use chrono::{DateTime, Datelike, Duration, TimeZone, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

#[derive(Deserialize)]
pub struct SummaryQ {
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    pub group_by: Option<GroupBy>,
    pub user_id: Option<Uuid>,
    pub provider_id: Option<String>,
    pub model_name: Option<String>,
}

fn range(q: &SummaryQ) -> (DateTime<Utc>, DateTime<Utc>) {
    let now = Utc::now();
    let from = q.from.unwrap_or_else(|| {
        Utc.with_ymd_and_hms(now.year(), now.month(), 1, 0, 0, 0)
            .unwrap()
    });
    (from, q.to.unwrap_or(now + Duration::days(1)))
}

fn filter(u: &AuthUser, q: &SummaryQ) -> ReportFilter {
    // member yalnızca kendi harcamasını görür
    ReportFilter {
        user_id: if u.is_admin() { q.user_id } else { Some(u.id) },
        provider_id: q.provider_id.clone(),
        model_name: q.model_name.clone(),
    }
}

pub async fn summary(
    u: AuthUser,
    State(s): State<AppState>,
    Query(q): Query<SummaryQ>,
) -> ApiResult<Json<Value>> {
    u.require_scope("costs:read")?;
    let (from, to) = range(&q);
    let rows = report::summary(
        &s.pool,
        from,
        to,
        q.group_by.unwrap_or(GroupBy::Day),
        &filter(&u, &q),
    )
    .await?;
    let total: i64 = rows.iter().map(|r| r.actual_usd_micro).sum();
    Ok(Json(
        json!({"from": from, "to": to, "total_actual_usd_micro": total, "rows": rows}),
    ))
}

pub async fn export_csv(
    u: AuthUser,
    State(s): State<AppState>,
    Query(q): Query<SummaryQ>,
) -> ApiResult<Response> {
    u.require_scope("costs:read")?;
    let (from, to) = range(&q);
    let rows = report::summary(
        &s.pool,
        from,
        to,
        q.group_by.unwrap_or(GroupBy::Day),
        &filter(&u, &q),
    )
    .await?;
    let mut resp = (StatusCode::OK, report::to_csv(&rows)).into_response();
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/csv; charset=utf-8"),
    );
    resp.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment; filename=\"maliyet.csv\""),
    );
    Ok(resp)
}

/// Pano: bugün/bu ay gerçek harcama, bekleyen tahminler, sağlayıcı bakiyeleri, bütçe doluluğu.
pub async fn overview(u: AuthUser, State(s): State<AppState>) -> ApiResult<Json<Value>> {
    u.require_scope("costs:read")?;
    let now = Utc::now();
    let day = Utc
        .with_ymd_and_hms(now.year(), now.month(), now.day(), 0, 0, 0)
        .unwrap();
    let month = Utc
        .with_ymd_and_hms(now.year(), now.month(), 1, 0, 0, 0)
        .unwrap();
    let uid = if u.is_admin() { None } else { Some(u.id) };
    let sum = |since: DateTime<Utc>| {
        let pool = s.pool.clone();
        async move {
            sqlx::query_scalar::<_, i64>("SELECT COALESCE(SUM(amount_usd_micro),0)::bigint FROM cost_records WHERE kind IN ('actual','adjustment') AND at >= $1 AND ($2::uuid IS NULL OR user_id = $2)").bind(since).bind(uid).fetch_one(&pool).await
        }
    };
    let pending: i64 = sqlx::query_scalar("SELECT COALESCE(SUM(cost_estimate_usd_micro),0)::bigint FROM jobs WHERE deleted_at IS NULL AND status NOT IN ('completed','failed','cancelled') AND approval_state <> 'rejected' AND cost_actual_usd_micro IS NULL AND (billing_job_id IS NULL OR billing_job_id = id) AND ($1::uuid IS NULL OR user_id = $1)").bind(uid).fetch_one(&s.pool).await?;
    let awaiting: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs WHERE status = 'awaiting_approval' AND deleted_at IS NULL AND ($1::uuid IS NULL OR user_id = $1)").bind(uid).fetch_one(&s.pool).await?;
    let providers: Vec<(String, Option<i64>, Option<DateTime<Utc>>)> = if u.is_admin() {
        sqlx::query_as(
            "SELECT id, last_balance_usd_micro, balance_checked_at FROM providers ORDER BY id",
        )
        .fetch_all(&s.pool)
        .await?
    } else {
        vec![]
    };
    let settings = ayzek_costs::load_org_settings(&s.pool).await?;
    Ok(Json(json!({
        "today_usd_micro": sum(day).await?, "month_usd_micro": sum(month).await?, "pending_estimate_usd_micro": pending, "awaiting_approval": awaiting,
        "providers": providers.iter().map(|p| json!({"id": p.0, "balance_usd_micro": p.1, "checked_at": p.2, "low": settings.low_balance_usd_micro.zip(p.1).map(|(t, b)| b < t).unwrap_or(false)})).collect::<Vec<_>>(),
        "approval_threshold_usd_micro": settings.approval_threshold_usd_micro,
    })))
}

pub async fn list_budgets(u: AuthUser, State(s): State<AppState>) -> ApiResult<Json<Value>> {
    u.require_admin()?;
    Ok(Json(json!(budget::list(&s.pool).await?)))
}

pub async fn create_budget(
    u: AuthUser,
    State(s): State<AppState>,
    Json(b): Json<NewBudget>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    u.require_admin()?;
    if b.limit_usd_micro < 0 {
        return Err(bad("limit negatif olamaz"));
    }
    if !matches!(b.scope, ayzek_costs::BudgetScope::Global) && b.scope_key.trim().is_empty() {
        return Err(bad(
            "bu kapsam için scope_key gerekli (kullanıcı kimliği / sağlayıcı / model adı)",
        ));
    }
    let created = budget::create(&s.pool, &b).await?;
    sqlx::query("INSERT INTO audit_log (actor_user_id, action, target_type, target_id, meta) VALUES ($1,'budget.create','budget',$2,$3)").bind(u.id).bind(created.id.to_string()).bind(json!({"scope": created.scope, "limit": created.limit_usd_micro, "mode": created.mode})).execute(&s.pool).await?;
    Ok((StatusCode::CREATED, Json(json!(created))))
}

#[derive(Deserialize)]
pub struct PatchBudget {
    pub active: bool,
}

pub async fn patch_budget(
    u: AuthUser,
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Json(p): Json<PatchBudget>,
) -> ApiResult<Json<Value>> {
    u.require_admin()?;
    if !budget::set_active(&s.pool, id, p.active).await? {
        return Err(not_found("bütçe"));
    }
    Ok(Json(json!({"ok": true})))
}

pub async fn delete_budget(
    u: AuthUser,
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    u.require_admin()?;
    if !budget::delete(&s.pool, id).await? {
        return Err(not_found("bütçe"));
    }
    Ok(Json(json!({"ok": true})))
}

/// Herkesin görebileceği organizasyon ayarları: rıza/aydınlatma metinleri + onay eşiği (şeffaflık).
pub async fn public_settings(_u: AuthUser, State(s): State<AppState>) -> ApiResult<Json<Value>> {
    let st = ayzek_costs::load_org_settings(&s.pool).await?;
    let name: Option<String> = sqlx::query_scalar("SELECT name FROM organization WHERE id = 1")
        .fetch_optional(&s.pool)
        .await?;
    Ok(Json(
        json!({"organization": name, "consent": st.consent, "approval_threshold_usd_micro": st.approval_threshold_usd_micro}),
    ))
}

pub async fn get_settings(u: AuthUser, State(s): State<AppState>) -> ApiResult<Json<OrgSettings>> {
    u.require_admin()?;
    Ok(Json(ayzek_costs::load_org_settings(&s.pool).await?))
}

pub async fn put_settings(
    u: AuthUser,
    State(s): State<AppState>,
    Json(st): Json<OrgSettings>,
) -> ApiResult<Json<OrgSettings>> {
    u.require_admin()?;
    if st
        .approval_threshold_usd_micro
        .map(|t| t < 0)
        .unwrap_or(false)
        || st.low_balance_usd_micro.map(|t| t < 0).unwrap_or(false)
    {
        return Err(bad("eşikler negatif olamaz"));
    }
    if !matches!(st.moderation.mode.as_str(), "off" | "flag" | "block")
        || !matches!(st.moderation.fail.as_str(), "open" | "closed")
    {
        return Err(bad("moderasyon ayarı geçersiz"));
    }
    ayzek_costs::save_org_settings(&s.pool, &st).await?;
    sqlx::query("INSERT INTO audit_log (actor_user_id, action, target_type, meta) VALUES ($1,'settings.update','organization',$2)").bind(u.id).bind(json!({"approval_threshold": st.approval_threshold_usd_micro, "consent_version": st.consent.version})).execute(&s.pool).await?;
    Ok(Json(st))
}
