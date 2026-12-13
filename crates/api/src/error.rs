// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ayzek_core::AppError;
use serde_json::json;

/// HTTP hata sarmalayıcısı: `{ "error": { "code", "message", "details"? } }`
#[derive(Debug)]
pub struct ApiError(pub AppError);

pub type ApiResult<T> = Result<T, ApiError>;

impl From<AppError> for ApiError {
    fn from(e: AppError) -> Self {
        ApiError(e)
    }
}
impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> Self {
        tracing::error!(error = %e, "veritabanı hatası");
        ApiError(AppError::Internal("veritabanı hatası".into()))
    }
}
impl From<ayzek_core::ProviderError> for ApiError {
    fn from(e: ayzek_core::ProviderError) -> Self {
        ApiError(AppError::Provider(e))
    }
}

pub fn bad(msg: impl Into<String>) -> ApiError {
    ApiError(AppError::BadRequest(msg.into()))
}
pub fn forbidden(msg: impl Into<String>) -> ApiError {
    ApiError(AppError::Forbidden(msg.into()))
}
pub fn not_found(what: &str) -> ApiError {
    ApiError(AppError::NotFound(what.into()))
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let e = self.0;
        let (status, message, details) = match &e {
            AppError::NotFound(w) => (StatusCode::NOT_FOUND, format!("{w} bulunamadı"), None),
            AppError::Unauthorized => (
                StatusCode::UNAUTHORIZED,
                "kimlik doğrulaması gerekli".to_string(),
                None,
            ),
            AppError::Forbidden(m) => (StatusCode::FORBIDDEN, m.clone(), None),
            AppError::BadRequest(m) => (StatusCode::BAD_REQUEST, m.clone(), None),
            AppError::Validation(v) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                "girdi doğrulanamadı".to_string(),
                Some(json!(v)),
            ),
            AppError::Conflict(m) => (StatusCode::CONFLICT, m.clone(), None),
            AppError::BudgetExceeded(m) => (StatusCode::CONFLICT, m.clone(), None),
            AppError::Provider(p) => (
                match p {
                    ayzek_core::ProviderError::RateLimited(_) => StatusCode::TOO_MANY_REQUESTS,
                    ayzek_core::ProviderError::InvalidInput(_)
                    | ayzek_core::ProviderError::Rejected(_) => StatusCode::UNPROCESSABLE_ENTITY,
                    ayzek_core::ProviderError::Auth(_) => StatusCode::BAD_GATEWAY,
                    _ => StatusCode::BAD_GATEWAY,
                },
                p.to_string(),
                None,
            ),
            AppError::Internal(_) => {
                tracing::error!(error = %e, "iç hata");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "iç hata".to_string(),
                    None,
                )
            }
        };
        let mut body = json!({"error": {"code": e.code(), "message": message}});
        if let Some(d) = details {
            body["error"]["details"] = d;
        }
        (status, Json(body)).into_response()
    }
}
