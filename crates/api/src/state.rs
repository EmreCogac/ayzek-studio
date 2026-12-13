// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use crate::hub::{EventHub, TicketStore};
use crate::ratelimit::RateLimiter;
use ayzek_core::crypto::MasterKey;
use ayzek_jobs::JobsCtx;
use ayzek_registry::ui::UiOverrides;
use metrics_exporter_prometheus::PrometheusHandle;
use secrecy::SecretString;
use sqlx::PgPool;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// Sağlayıcı anahtarı değişince (admin panel) sağlayıcı nesnesine uygulayan kanca.
pub type KeyHook = Arc<dyn Fn(Option<SecretString>) + Send + Sync>;

#[derive(Clone)]
pub struct ApiConfig {
    pub jwt_secret: SecretString,
    pub access_ttl: Duration,
    pub refresh_ttl: Duration,
    pub cookie_secure: bool,
    pub max_upload_bytes: usize,
    pub cors_origins: Vec<String>,
    pub signed_url_ttl: Duration,
    /// S3 imzalı doğrudan URL kullan (S3 uç noktası tarayıcıdan erişilebilirse). Varsayılan: uygulama üzerinden imzalı `/content`.
    pub use_presigned_urls: bool,
    pub metrics_token: Option<SecretString>,
    /// Ortam değişkeninden gelen sağlayıcı anahtarı var mı? (provider_id → var/yok) — yalnızca durum göstergesi.
    pub env_keys: HashMap<String, bool>,
}

impl ApiConfig {
    pub fn for_tests() -> Self {
        ApiConfig {
            jwt_secret: SecretString::from("test-jwt-secret-test-jwt-secret-1234"),
            access_ttl: Duration::from_secs(900),
            refresh_ttl: Duration::from_secs(86_400 * 14),
            cookie_secure: false,
            max_upload_bytes: 100 * 1024 * 1024,
            cors_origins: vec![],
            signed_url_ttl: Duration::from_secs(900),
            use_presigned_urls: false,
            metrics_token: None,
            env_keys: HashMap::new(),
        }
    }
}

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub jobs: JobsCtx,
    pub cfg: Arc<ApiConfig>,
    pub master_key: MasterKey,
    pub ui: Arc<UiOverrides>,
    pub key_hooks: Arc<HashMap<String, KeyHook>>,
    pub limiter: Arc<RateLimiter>,
    pub tickets: Arc<TicketStore>,
    pub hub: EventHub,
    pub metrics: Option<PrometheusHandle>,
    pub web_dir: Option<PathBuf>,
}
