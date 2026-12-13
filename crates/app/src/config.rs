// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Ortam değişkenlerinden yapılandırma (`config` crate). Sır değerleri asla loglanmaz.
use anyhow::{bail, Context, Result};
use secrecy::SecretString;
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Debug, Deserialize, Clone)]
pub struct RawConfig {
    pub database_url: String,
    #[serde(default = "d_bind")]
    pub bind: String,
    /// Boşsa webhook gönderilmez; yalnızca poller çalışır (K-7).
    #[serde(default)]
    pub public_base_url: String,
    /// 32 baytlık base64 ana anahtar (sağlayıcı key'lerini şifreler).
    pub app_master_key: String,
    #[serde(default)]
    pub app_master_key_new: String,
    pub hook_secret: String,
    pub jwt_secret: String,
    #[serde(default = "d_web")]
    pub web_dir: String,
    #[serde(default = "d_cfg")]
    pub config_dir: String,
    #[serde(default)]
    pub muapi_api_key: String,
    #[serde(default = "d_origin")]
    pub muapi_origin: String,
    /// Yalnızca demo/geliştirme: sahte sağlayıcıyı kaydet.
    #[serde(default)]
    pub enable_mock_provider: bool,
    #[serde(default)]
    pub cookie_secure: bool,
    #[serde(default)]
    pub cors_origins: String,
    #[serde(default)]
    pub metrics_token: String,
    #[serde(default = "d_upload")]
    pub max_upload_mb: usize,
    #[serde(default = "d_storage")]
    pub storage_backend: String,
    #[serde(default = "d_data")]
    pub data_dir: String,
    #[serde(default)]
    pub s3_endpoint: String,
    #[serde(default)]
    pub s3_bucket: String,
    #[serde(default = "d_region")]
    pub s3_region: String,
    #[serde(default)]
    pub s3_access_key: String,
    #[serde(default)]
    pub s3_secret_key: String,
    #[serde(default)]
    pub s3_allow_http: bool,
    /// S3 uç noktası tarayıcıdan erişilebilirse imzalı doğrudan URL kullan.
    #[serde(default)]
    pub s3_presign: bool,
    #[serde(default = "d_conc")]
    pub worker_concurrency: usize,
    #[serde(default = "d_render")]
    pub render_concurrency: usize,
    #[serde(default = "d_log")]
    pub log_format: String,
}

fn d_bind() -> String {
    "127.0.0.1:8080".into()
}
fn d_web() -> String {
    "web/dist".into()
}
fn d_cfg() -> String {
    "config".into()
}
fn d_origin() -> String {
    "https://api.muapi.ai".into()
}
fn d_upload() -> usize {
    200
}
fn d_storage() -> String {
    "local".into()
}
fn d_data() -> String {
    "data".into()
}
fn d_region() -> String {
    "us-east-1".into()
}
fn d_conc() -> usize {
    4
}
fn d_render() -> usize {
    1
}
fn d_log() -> String {
    "pretty".into()
}

pub fn load() -> Result<RawConfig> {
    let c = config::Config::builder()
        .add_source(config::Environment::default().try_parsing(true))
        .build()
        .context("ortam okunamadı")?;
    let cfg: RawConfig = c.try_deserialize().context("yapılandırma eksik/geçersiz (DATABASE_URL, APP_MASTER_KEY, HOOK_SECRET, JWT_SECRET zorunlu)")?;
    cfg.validate()?;
    Ok(cfg)
}

impl RawConfig {
    pub fn validate(&self) -> Result<()> {
        if self.jwt_secret.len() < 32 {
            bail!("JWT_SECRET en az 32 karakter olmalı");
        }
        if self.hook_secret.len() < 16 {
            bail!("HOOK_SECRET en az 16 karakter olmalı");
        }
        ayzek_core::crypto::MasterKey::from_base64(&self.app_master_key)
            .map_err(|e| anyhow::anyhow!("APP_MASTER_KEY: {e}"))?;
        if self.storage_backend == "s3"
            && (self.s3_bucket.is_empty()
                || self.s3_access_key.is_empty()
                || self.s3_secret_key.is_empty())
        {
            bail!("STORAGE_BACKEND=s3 için S3_BUCKET, S3_ACCESS_KEY, S3_SECRET_KEY gerekli");
        }
        if !self.public_base_url.is_empty() && !self.public_base_url.starts_with("http") {
            bail!("PUBLIC_BASE_URL http(s):// ile başlamalı (boş bırakılırsa yalnızca poller çalışır)");
        }
        Ok(())
    }

    pub fn public_base_url(&self) -> Option<String> {
        (!self.public_base_url.trim().is_empty()).then(|| {
            self.public_base_url
                .trim()
                .trim_end_matches('/')
                .to_string()
        })
    }
    pub fn cors(&self) -> Vec<String> {
        self.cors_origins
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    }
    pub fn web_dir(&self) -> Option<PathBuf> {
        let p = PathBuf::from(&self.web_dir);
        p.join("index.html").exists().then_some(p)
    }
    pub fn secret(s: &str) -> SecretString {
        SecretString::from(s.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> RawConfig {
        RawConfig {
            database_url: "postgres://x".into(),
            bind: d_bind(),
            public_base_url: String::new(),
            app_master_key: secrecy::ExposeSecret::expose_secret(
                &ayzek_core::crypto::MasterKey::random().to_base64(),
            )
            .to_string(),
            app_master_key_new: String::new(),
            hook_secret: "h".repeat(16),
            jwt_secret: "j".repeat(32),
            web_dir: d_web(),
            config_dir: d_cfg(),
            muapi_api_key: String::new(),
            muapi_origin: d_origin(),
            enable_mock_provider: false,
            cookie_secure: false,
            cors_origins: "http://a.io, http://b.io".into(),
            metrics_token: String::new(),
            max_upload_mb: 200,
            storage_backend: "local".into(),
            data_dir: d_data(),
            s3_endpoint: String::new(),
            s3_bucket: String::new(),
            s3_region: d_region(),
            s3_access_key: String::new(),
            s3_secret_key: String::new(),
            s3_allow_http: false,
            s3_presign: false,
            worker_concurrency: 4,
            render_concurrency: 1,
            log_format: d_log(),
        }
    }

    #[test]
    fn validation_rules() {
        assert!(base().validate().is_ok());
        let mut c = base();
        c.jwt_secret = "kisa".into();
        assert!(c.validate().is_err());
        let mut c = base();
        c.app_master_key = "yanlis".into();
        assert!(c.validate().is_err());
        let mut c = base();
        c.storage_backend = "s3".into();
        assert!(c.validate().is_err());
        let mut c = base();
        c.public_base_url = "ftp://x".into();
        assert!(c.validate().is_err());
    }

    #[test]
    fn empty_public_url_means_no_webhook_and_cors_parses() {
        let c = base();
        assert_eq!(c.public_base_url(), None);
        assert_eq!(c.cors(), vec!["http://a.io", "http://b.io"]);
        let mut c = base();
        c.public_base_url = "https://app.example/".into();
        assert_eq!(c.public_base_url().as_deref(), Some("https://app.example"));
    }
}
