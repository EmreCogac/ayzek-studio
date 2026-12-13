// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use thiserror::Error;

/// Uygulama genelinde HTTP'ye eşlenebilen hata.
#[derive(Debug, Error)]
pub enum AppError {
    #[error("bulunamadı: {0}")]
    NotFound(String),
    #[error("yetkisiz")]
    Unauthorized,
    #[error("erişim yok: {0}")]
    Forbidden(String),
    #[error("geçersiz istek: {0}")]
    BadRequest(String),
    #[error("doğrulama hatası")]
    Validation(Vec<String>),
    #[error("çakışma: {0}")]
    Conflict(String),
    #[error("bütçe aşıldı: {0}")]
    BudgetExceeded(String),
    #[error("sağlayıcı hatası: {0}")]
    Provider(#[from] ProviderError),
    #[error("iç hata: {0}")]
    Internal(String),
}

pub type AppResult<T> = Result<T, AppError>;

impl AppError {
    pub fn internal(e: impl std::fmt::Display) -> Self {
        AppError::Internal(e.to_string())
    }
    /// Kararlı, makine okunur hata kodu.
    pub fn code(&self) -> &'static str {
        match self {
            AppError::NotFound(_) => "not_found",
            AppError::Unauthorized => "unauthorized",
            AppError::Forbidden(_) => "forbidden",
            AppError::BadRequest(_) => "bad_request",
            AppError::Validation(_) => "validation_failed",
            AppError::Conflict(_) => "conflict",
            AppError::BudgetExceeded(_) => "budget_exceeded",
            AppError::Provider(_) => "provider_error",
            AppError::Internal(_) => "internal",
        }
    }
}

/// Sağlayıcı çağrılarının sınıflandırılmış hataları (routing/fallback bunlara bakar).
#[derive(Debug, Clone, Error)]
pub enum ProviderError {
    #[error("sağlayıcı kullanılamıyor: {0}")]
    Unavailable(String),
    #[error("istek sınırı aşıldı: {0}")]
    RateLimited(String),
    #[error("girdi reddedildi: {0}")]
    InvalidInput(String),
    #[error("içerik reddedildi: {0}")]
    Rejected(String),
    #[error("kimlik doğrulama başarısız: {0}")]
    Auth(String),
    #[error("desteklenmiyor: {0}")]
    Unsupported(String),
    #[error("zaman aşımı: {0}")]
    Timeout(String),
    #[error("beklenmeyen yanıt: {0}")]
    Protocol(String),
}

impl ProviderError {
    /// Fallback'e geçmeye değer mi (kullanıcı hatası değil, sağlayıcı sorunu)?
    pub fn is_fallbackable(&self) -> bool {
        matches!(
            self,
            ProviderError::Unavailable(_)
                | ProviderError::RateLimited(_)
                | ProviderError::Timeout(_)
                | ProviderError::Auth(_)
        )
    }
    pub fn code(&self) -> &'static str {
        match self {
            ProviderError::Unavailable(_) => "provider_unavailable",
            ProviderError::RateLimited(_) => "rate_limited",
            ProviderError::InvalidInput(_) => "invalid_input",
            ProviderError::Rejected(_) => "content_rejected",
            ProviderError::Auth(_) => "provider_auth",
            ProviderError::Unsupported(_) => "unsupported",
            ProviderError::Timeout(_) => "timeout",
            ProviderError::Protocol(_) => "protocol",
        }
    }
}
