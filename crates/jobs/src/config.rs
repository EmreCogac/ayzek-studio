// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use ayzek_core::provider::ProviderRegistry;
use ayzek_registry::Overrides;
use ayzek_storage::StorageCtx;
use secrecy::SecretString;
use sqlx::PgPool;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct JobsConfig {
    pub poll_initial: Duration,
    pub poll_max: Duration,
    pub poll_factor: f64,
    /// capability → azami süre (sn). Anahtar yoksa `default_timeout`.
    pub timeouts_secs: HashMap<String, u64>,
    pub default_timeout: Duration,
    pub lease: Duration,
    pub max_task_attempts: i32,
    /// `submitting`'de takılı kalan job'lar bu süre sonra `submit_unknown` ile kapatılır.
    pub reconcile_after: Duration,
    pub sync_interval: Duration,
    pub balance_interval: Duration,
    pub concurrency: usize,
    pub render_concurrency: usize,
    /// Sağlayıcı yükleme sınırları (bayt): görsel / video / diğer (SPEC 1.4).
    pub upload_limit_image: u64,
    pub upload_limit_video: u64,
    pub upload_limit_other: u64,
}

impl Default for JobsConfig {
    fn default() -> Self {
        let t = |k: &str, s: u64| (k.to_string(), s);
        JobsConfig {
            poll_initial: Duration::from_secs(2),
            poll_max: Duration::from_secs(30),
            poll_factor: 1.6,
            timeouts_secs: [
                t("image_to_video", 1200),
                t("text_to_video", 1200),
                t("reference_to_video", 1200),
                t("video_extend", 1200),
                t("video_edit", 1200),
                t("talking_avatar", 1800),
                t("lipsync", 1800),
                t("dubbing", 1800),
                t("lora_training", 7200),
                t("music", 900),
            ]
            .into(),
            default_timeout: Duration::from_secs(600),
            lease: Duration::from_secs(120),
            max_task_attempts: 5,
            reconcile_after: Duration::from_secs(120),
            sync_interval: Duration::from_secs(6 * 3600),
            balance_interval: Duration::from_secs(1800),
            concurrency: 4,
            render_concurrency: 1,
            upload_limit_image: 10 * 1024 * 1024,
            upload_limit_video: 50 * 1024 * 1024,
            upload_limit_other: 10 * 1024 * 1024,
        }
    }
}

impl JobsConfig {
    pub fn timeout_for(&self, capability: Option<&str>) -> Duration {
        capability
            .and_then(|c| self.timeouts_secs.get(c))
            .map(|s| Duration::from_secs(*s))
            .unwrap_or(self.default_timeout)
    }

    /// n. yoklamadan sonraki bekleme: üstel backoff 2 sn → 30 sn.
    pub fn poll_delay(&self, n: u32) -> Duration {
        let ms = self.poll_initial.as_millis() as f64 * self.poll_factor.powi(n as i32);
        Duration::from_millis(ms.min(self.poll_max.as_millis() as f64) as u64)
    }
}

/// Handler'ların ortak bağlamı.
#[derive(Clone)]
pub struct JobsCtx {
    pub pool: PgPool,
    pub providers: ProviderRegistry,
    pub storage: StorageCtx,
    pub overrides: Arc<Overrides>,
    pub hook_secret: SecretString,
    /// Boşsa webhook gönderilmez; yalnızca poller çalışır (K-7).
    pub public_base_url: Option<String>,
    pub cfg: Arc<JobsConfig>,
    /// Dış crate'lerin kaydettiği görev işleyicileri (flow_step, render ...).
    pub extra: Arc<HashMap<String, Arc<dyn crate::handlers::TaskHandler>>>,
}

impl JobsCtx {
    pub fn with_handler(mut self, kind: &str, h: Arc<dyn crate::handlers::TaskHandler>) -> Self {
        let mut m = (*self.extra).clone();
        m.insert(kind.to_string(), h);
        self.extra = Arc::new(m);
        self
    }

    pub fn hook_url(&self, provider: &str, job_id: uuid::Uuid) -> Option<String> {
        let base = self.public_base_url.as_ref()?.trim_end_matches('/');
        if base.is_empty() {
            return None;
        }
        Some(format!(
            "{base}/hooks/{provider}/{job_id}/{}",
            ayzek_core::crypto::hook_token(&self.hook_secret, &job_id)
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poll_backoff_grows_from_2s_to_30s_cap() {
        let c = JobsConfig::default();
        assert_eq!(c.poll_delay(0), Duration::from_secs(2));
        assert!(c.poll_delay(1) > c.poll_delay(0));
        assert_eq!(c.poll_delay(50), Duration::from_secs(30));
        let mut last = Duration::ZERO;
        for n in 0..20 {
            let d = c.poll_delay(n);
            assert!(d >= last && d <= Duration::from_secs(30));
            last = d;
        }
    }

    #[test]
    fn timeouts_per_capability() {
        let c = JobsConfig::default();
        assert_eq!(
            c.timeout_for(Some("talking_avatar")),
            Duration::from_secs(1800)
        );
        assert_eq!(
            c.timeout_for(Some("image_to_video")),
            Duration::from_secs(1200)
        );
        assert_eq!(c.timeout_for(Some("tts")), Duration::from_secs(600));
        assert_eq!(c.timeout_for(None), Duration::from_secs(600));
    }
}
