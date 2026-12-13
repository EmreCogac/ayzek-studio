// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Sağlayıcı soyutlaması (ADR-0002): çekirdek `Provider` trait'i + opsiyonel uzantılar.
use crate::capability::Capability;
use crate::error::ProviderError;
use crate::money::Usd;
use async_trait::async_trait;
use bytes::Bytes;
use futures::stream::BoxStream;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

pub type ProviderResult<T> = Result<T, ProviderError>;

/// Sağlayıcıdaki bir modele işaret eder.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ModelRef {
    pub provider: String,
    pub name: String,
}

/// Katalog listesindeki hafif kayıt (şema yok).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ModelSummary {
    pub name: String,
    pub description: String,
    pub category: String,
    pub family: String,
    pub group_of: String,
    /// Katalogdaki statik/liste maliyeti (USD).
    pub list_cost: Option<Usd>,
    pub dynamic_pricing: bool,
    pub estimate_supported: bool,
    pub endpoint: String,
    pub input_fields: Vec<String>,
    pub required_fields: Vec<String>,
    pub enabled: bool,
    pub coming_soon: bool,
    /// Sağlayıcının verdiği kalite ipucu (varsa).
    pub quality_hint: Option<String>,
    /// Ham liste kaydı (hash ve denetim için).
    pub raw: Value,
}

/// Şema dahil tam model tanımı. `form_schema`: normalize edilmiş JSON Schema (+ `x-order`, `x-field`, `x-role`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelDescriptor {
    pub summary: ModelSummary,
    pub raw_schema: Value,
    pub output_schema: Value,
    pub form_schema: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EstimateSource {
    EstimateEndpoint,
    StaticList,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Estimate {
    pub usd: Usd,
    pub source: EstimateSource,
}

/// Yüklenecek medya (bellekte).
#[derive(Debug, Clone)]
pub struct MediaSource {
    pub data: Bytes,
    pub filename: String,
    pub mime: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderAsset {
    pub url: String,
    /// Bilinen/varsayılan geçerlilik sonu (sağlayıcı URL'leri ≈1 saatte ölür).
    pub expires_at: Option<chrono::DateTime<chrono::Utc>>,
}

#[derive(Debug, Clone)]
pub struct SubmitRequest {
    pub model: String,
    /// Katalogdaki uç nokta (ör. `/api/v1/grok-imagine-...`).
    pub endpoint: String,
    /// Sağlayıcıya özgü, kanonik eşleme uygulanmış ham girdi.
    pub input: Value,
    /// Boşsa webhook gönderilmez (PUBLIC_BASE_URL yok).
    pub webhook_url: Option<String>,
    pub idempotency_key: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProviderCost {
    pub amount_usd: Option<Usd>,
    pub refunded: bool,
    pub raw: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderPhase {
    Queued,
    Running,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubmitAck {
    pub external_id: String,
    pub phase: ProviderPhase,
    pub cost: Option<ProviderCost>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobSnapshot {
    pub phase: ProviderPhase,
    /// Sağlayıcı çıktı URL'leri (geçici).
    pub outputs: Vec<String>,
    /// Metin çıktıları (LLM, STT vb.).
    pub text: Option<String>,
    pub cost: Option<ProviderCost>,
    pub error: Option<String>,
    pub nsfw: Option<bool>,
    pub raw: Value,
}

/// Webhook ipucu: yalnızca "git poll et" der, içeriğe güvenilmez.
#[derive(Debug, Clone, Default)]
pub struct WebhookHint {
    pub external_id: Option<String>,
    pub status: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CancelSupport {
    None,
    Experimental,
    Stable,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ProviderCapabilities {
    pub webhook: bool,
    pub cancel: CancelSupport,
    pub sandbox: bool,
    pub llm: bool,
    pub llm_stream: bool,
    pub voices: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProviderBalance {
    pub usd: Option<Usd>,
    pub raw: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceInfo {
    pub id: String,
    pub name: String,
    pub language: Option<String>,
    pub preview_url: Option<String>,
    /// Bu sesi üreten TTS modeli (varsa).
    pub model: Option<String>,
    pub cloned: bool,
}

/// Opsiyonel: ses kütüphanesi ve klon onayı (6.2.4).
#[async_trait]
pub trait VoiceOps: Send + Sync {
    async fn list_voices(&self) -> ProviderResult<Vec<VoiceInfo>>;
    /// Onay adımı olan klon sağlayıcıları için (ör. `/{request_id}/confirm`).
    async fn confirm_clone(&self, external_id: &str) -> ProviderResult<()>;
    async fn delete_voice(&self, voice_id: &str) -> ProviderResult<()>;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LlmRequest {
    pub model: String,
    pub messages: Vec<LlmMessage>,
    pub temperature: Option<f32>,
    pub max_tokens: Option<u32>,
    /// JSON çıktı iste.
    pub json: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmResponse {
    pub text: String,
    pub cost: Option<Usd>,
}

/// Opsiyonel: LLM (tek seferlik ve akış).
#[async_trait]
pub trait LlmOps: Send + Sync {
    async fn complete(&self, req: LlmRequest) -> ProviderResult<LlmResponse>;
    /// Delta metin akışı (SSE `data: [DONE]` bitişi sağlayıcı içinde çözülür).
    async fn stream(
        &self,
        req: LlmRequest,
    ) -> ProviderResult<BoxStream<'static, ProviderResult<String>>>;
}

#[async_trait]
pub trait Provider: Send + Sync {
    fn id(&self) -> &str;
    fn capabilities(&self) -> ProviderCapabilities;
    /// Ağ etkinliği (katalog senkronu, bakiye) için gerekli kimlik bilgisi var mı? `false` ise periyodik görevler **hiç istek atmaz**.
    fn is_configured(&self) -> bool {
        true
    }
    async fn list_models(&self) -> ProviderResult<Vec<ModelSummary>>;
    async fn fetch_model(&self, name: &str) -> ProviderResult<ModelDescriptor>;
    /// Sağlayıcıya özgü kalite katmanı ipuçları (model adı → "best|balanced|..."); varsayılan boş.
    async fn quality_hints(&self) -> ProviderResult<HashMap<String, String>> {
        Ok(HashMap::new())
    }
    async fn estimate_cost(&self, model: &str, input: &Value) -> ProviderResult<Estimate>;
    async fn upload(&self, src: MediaSource) -> ProviderResult<ProviderAsset>;
    async fn submit(&self, req: SubmitRequest) -> ProviderResult<SubmitAck>;
    async fn poll(&self, external_id: &str) -> ProviderResult<JobSnapshot>;
    async fn cancel(&self, external_id: &str) -> ProviderResult<()>;
    async fn delete_media(&self, external_id: &str) -> ProviderResult<()>;
    async fn account_balance(&self) -> ProviderResult<ProviderBalance>;
    fn parse_webhook(&self, headers: &http::HeaderMap, body: &[u8]) -> ProviderResult<WebhookHint>;
    fn voice_ops(&self) -> Option<&dyn VoiceOps> {
        None
    }
    fn llm_ops(&self) -> Option<&dyn LlmOps> {
        None
    }
}

/// Kayıtlı sağlayıcılar. `app` doldurur; `jobs` yalnızca bunu görür.
#[derive(Clone, Default)]
pub struct ProviderRegistry {
    map: HashMap<String, Arc<dyn Provider>>,
}

impl ProviderRegistry {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn register(&mut self, p: Arc<dyn Provider>) {
        self.map.insert(p.id().to_string(), p);
    }
    pub fn get(&self, id: &str) -> Option<Arc<dyn Provider>> {
        self.map.get(id).cloned()
    }
    pub fn ids(&self) -> Vec<String> {
        let mut v: Vec<String> = self.map.keys().cloned().collect();
        v.sort();
        v
    }
}

/// Capability tespiti için model özeti + isteğe bağlı sağlayıcı ipucu yardımcıları.
pub fn capabilities_to_strings(caps: &[Capability]) -> Vec<String> {
    caps.iter().map(|c| c.as_str().to_string()).collect()
}
