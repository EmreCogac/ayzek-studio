// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use crate::state::AppState;
use axum::extract::State;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use secrecy::ExposeSecret;
use serde_json::json;

pub async fn healthz() -> Json<serde_json::Value> {
    Json(json!({"status": "ok"}))
}

/// Hazırlık: DB erişimi + migration uygulanmış mı.
pub async fn readyz(State(s): State<AppState>) -> impl IntoResponse {
    let v: Result<Option<i64>, _> = sqlx::query_scalar("SELECT MAX(version) FROM _sqlx_migrations")
        .fetch_one(&s.pool)
        .await;
    match v {
        Ok(Some(ver)) => (
            StatusCode::OK,
            Json(json!({"status": "ready", "migration": ver})),
        ),
        Ok(None) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"status": "migrations_missing"})),
        ),
        Err(e) => {
            tracing::error!(error = %e, "readyz");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({"status": "db_unavailable"})),
            )
        }
    }
}

pub async fn metrics(State(s): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    if let Some(tok) = &s.cfg.metrics_token {
        let ok = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .map(|t| ayzek_core::crypto::constant_time_eq(t, tok.expose_secret()))
            .unwrap_or(false);
        if !ok {
            return (StatusCode::UNAUTHORIZED, String::new());
        }
    }
    match &s.metrics {
        Some(h) => (StatusCode::OK, h.render()),
        None => (StatusCode::NOT_FOUND, String::new()),
    }
}
