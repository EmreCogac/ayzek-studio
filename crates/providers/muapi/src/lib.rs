// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! muapi.ai sağlayıcısı. Tüm testler `wiremock` + repodaki fixture'larla çalışır; **gerçek istek atılmaz**.
pub mod parse;
pub mod schema;

use async_trait::async_trait;
use ayzek_core::provider::*;
use ayzek_core::{ProviderError, Usd};
use futures::stream::BoxStream;
use futures::StreamExt;
use reqwest::{Method, RequestBuilder, Response, StatusCode};
use secrecy::{ExposeSecret, SecretString};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;

pub const PROVIDER_ID: &str = "muapi";

#[derive(Debug, Clone)]
pub struct MuapiConfig {
    /// Örn. `https://api.muapi.ai` (sonunda `/` yok).
    pub origin: String,
    pub timeout: Duration,
    /// `GET` isteklerinde geçici hatalar için yeniden deneme sayısı.
    pub get_retries: u32,
}

impl Default for MuapiConfig {
    fn default() -> Self {
        MuapiConfig {
            origin: "https://api.muapi.ai".into(),
            timeout: Duration::from_secs(60),
            get_retries: 2,
        }
    }
}

#[derive(Clone)]
pub struct MuapiProvider {
    cfg: MuapiConfig,
    http: reqwest::Client,
    key: Arc<RwLock<Option<SecretString>>>,
}

impl MuapiProvider {
    pub fn new(cfg: MuapiConfig, key: Option<SecretString>) -> Self {
        let http = reqwest::Client::builder()
            .timeout(cfg.timeout)
            .user_agent("ayzek-studio/0.1")
            .build()
            .expect("http client");
        MuapiProvider {
            cfg,
            http,
            key: Arc::new(RwLock::new(key)),
        }
    }

    /// Admin panelinden anahtar değişince çağrılır.
    pub fn set_api_key(&self, key: Option<SecretString>) {
        *self.key.write().unwrap() = key;
    }
    pub fn has_key(&self) -> bool {
        self.key.read().unwrap().is_some()
    }

    fn api(&self, path: &str) -> String {
        format!(
            "{}/api/v1/{}",
            self.cfg.origin,
            path.trim_start_matches('/')
        )
    }

    /// Katalogdaki `endpoint` ("/api/v1/slug") → tam URL.
    fn endpoint_url(&self, endpoint: &str) -> String {
        if endpoint.starts_with("http") {
            endpoint.to_string()
        } else if endpoint.starts_with("/api/") || endpoint.starts_with("/v1/") {
            format!("{}{}", self.cfg.origin, endpoint)
        } else {
            self.api(endpoint)
        }
    }

    fn req(&self, method: Method, url: &str) -> RequestBuilder {
        let mut r = self.http.request(method, url);
        if let Some(k) = self.key.read().unwrap().as_ref() {
            r = r.header("x-api-key", k.expose_secret());
        }
        r
    }

    fn require_key(&self) -> ProviderResult<()> {
        if self.has_key() {
            Ok(())
        } else {
            Err(ProviderError::Auth(
                "muapi API anahtarı ayarlanmamış".into(),
            ))
        }
    }

    async fn send(&self, rb: RequestBuilder) -> ProviderResult<Response> {
        rb.send().await.map_err(|e| {
            if e.is_timeout() {
                ProviderError::Timeout(e.to_string())
            } else {
                ProviderError::Unavailable(sanitize(&e.to_string()))
            }
        })
    }

    /// GET: geçici hatalarda (5xx/bağlantı) kısa backoff ile yeniden dener.
    async fn get_json(&self, url: &str) -> ProviderResult<(Value, http::HeaderMap)> {
        let mut attempt = 0;
        loop {
            let res = self.send(self.req(Method::GET, url)).await;
            let retryable = match &res {
                Ok(r) => r.status().is_server_error(),
                Err(ProviderError::Unavailable(_)) | Err(ProviderError::Timeout(_)) => true,
                _ => false,
            };
            if retryable && attempt < self.cfg.get_retries {
                attempt += 1;
                tokio::time::sleep(Duration::from_millis(200 * (1 << attempt))).await;
                continue;
            }
            return Self::read_json(res?).await;
        }
    }

    async fn read_json(resp: Response) -> ProviderResult<(Value, http::HeaderMap)> {
        let status = resp.status();
        let headers = resp.headers().clone();
        let text = resp
            .text()
            .await
            .map_err(|e| ProviderError::Unavailable(sanitize(&e.to_string())))?;
        if !status.is_success() {
            return Err(map_status(status, &text));
        }
        if text.trim().is_empty() {
            return Ok((json!({}), headers));
        }
        let v: Value = serde_json::from_str(&text)
            .map_err(|e| ProviderError::Protocol(format!("JSON değil: {e}")))?;
        Ok((v, headers))
    }
}

/// Hata gövdesinden kullanıcıya gösterilebilir ayrıntı (payload/anahtar sızdırmadan; legacy davranışı).
fn detail_of(body: &str) -> String {
    let Ok(v) = serde_json::from_str::<Value>(body) else {
        return String::new();
    };
    match v.get("detail") {
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|d| d.get("msg").and_then(|m| m.as_str()))
            .collect::<Vec<_>>()
            .join("; "),
        Some(Value::String(s)) => s.clone(),
        _ => v
            .get("error")
            .or_else(|| v.get("message"))
            .and_then(|m| m.as_str())
            .unwrap_or("")
            .to_string(),
    }
}

fn sanitize(s: &str) -> String {
    // reqwest hata metni URL içerebilir; sorgu parametrelerini (webhook token'ı) at.
    let mut out = String::new();
    for part in s.split_whitespace() {
        let cut = part.split('?').next().unwrap_or(part);
        out.push_str(cut);
        out.push(' ');
    }
    out.trim().to_string()
}

pub fn map_status(status: StatusCode, body: &str) -> ProviderError {
    let d = detail_of(body);
    let msg = |default: &str| {
        if d.is_empty() {
            format!("{default} (HTTP {})", status.as_u16())
        } else {
            format!("{d} (HTTP {})", status.as_u16())
        }
    };
    match status.as_u16() {
        401 | 403 => ProviderError::Auth(msg("kimlik doğrulama")),
        402 => ProviderError::Rejected(msg("sağlayıcı bakiyesi yetersiz")),
        408 | 504 => ProviderError::Timeout(msg("zaman aşımı")),
        429 => ProviderError::RateLimited(msg("istek sınırı")),
        400 | 404 | 409 | 413 | 415 | 422 => ProviderError::InvalidInput(msg("geçersiz istek")),
        500..=599 => ProviderError::Unavailable(msg("sağlayıcı hatası")),
        _ => ProviderError::Protocol(msg("beklenmeyen yanıt")),
    }
}

fn hdr<'a>(h: &'a http::HeaderMap, name: &str) -> Option<&'a str> {
    h.get(name).and_then(|v| v.to_str().ok())
}

#[async_trait]
impl Provider for MuapiProvider {
    fn id(&self) -> &str {
        PROVIDER_ID
    }

    fn is_configured(&self) -> bool {
        self.has_key()
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            webhook: true,
            cancel: CancelSupport::None,
            sandbox: true,
            llm: true,
            llm_stream: true,
            voices: true,
        }
    }

    async fn list_models(&self) -> ProviderResult<Vec<ModelSummary>> {
        let (v, _) = self.get_json(&self.api("models")).await?;
        let arr = v
            .get("models")
            .and_then(|m| m.as_array())
            .or_else(|| v.as_array())
            .ok_or_else(|| ProviderError::Protocol("models listesi yok".into()))?;
        Ok(arr.iter().filter_map(parse::summary_from_record).collect())
    }

    async fn fetch_model(&self, name: &str) -> ProviderResult<ModelDescriptor> {
        let (v, _) = self.get_json(&self.api(&format!("models/{name}"))).await?;
        let summary = parse::summary_from_record(&v)
            .ok_or_else(|| ProviderError::Protocol("model kaydı çözülemedi".into()))?;
        let raw = schema::extract_input_schema(&v);
        let form = schema::normalize_input_schema(&raw, &summary.input_fields);
        Ok(ModelDescriptor {
            summary,
            raw_schema: raw,
            output_schema: schema::extract_output_schema(&v),
            form_schema: form,
        })
    }

    /// OpenAPI operasyon özetlerindeki "ad (balanced)" etiketlerinden kalite katmanı.
    async fn quality_hints(&self) -> ProviderResult<HashMap<String, String>> {
        let (v, _) = self
            .get_json(&format!("{}/openapi.json", self.cfg.origin))
            .await?;
        let re = regex::Regex::new(r"\((best|balanced|fast|budget)\)\s*$").expect("regex");
        let mut out = HashMap::new();
        if let Some(paths) = v.get("paths").and_then(|p| p.as_object()) {
            for (path, ops) in paths {
                let Some(slug) = path.strip_prefix("/api/v1/") else {
                    continue;
                };
                if slug.contains('/') {
                    continue;
                }
                if let Some(ops) = ops.as_object() {
                    for op in ops.values() {
                        if let Some(sum) = op.get("summary").and_then(|s| s.as_str()) {
                            if let Some(c) = re.captures(sum) {
                                out.insert(slug.to_string(), c[1].to_ascii_lowercase());
                            }
                        }
                    }
                }
            }
        }
        Ok(out)
    }

    async fn estimate_cost(&self, model: &str, input: &Value) -> ProviderResult<Estimate> {
        self.require_key()?;
        let resp = self
            .send(
                self.req(
                    Method::POST,
                    &self.api(&format!("models/{model}/estimate-cost")),
                )
                .json(input),
            )
            .await?;
        let (v, _) = Self::read_json(resp).await?;
        let usd = parse::parse_estimate(&v).ok_or_else(|| {
            ProviderError::Protocol("estimate-cost yanıtında USD tutarı bulunamadı".into())
        })?;
        Ok(Estimate {
            usd,
            source: EstimateSource::EstimateEndpoint,
        })
    }

    async fn upload(&self, src: MediaSource) -> ProviderResult<ProviderAsset> {
        self.require_key()?;
        let part = reqwest::multipart::Part::bytes(src.data.to_vec())
            .file_name(src.filename.clone())
            .mime_str(&src.mime)
            .map_err(|e| ProviderError::InvalidInput(e.to_string()))?;
        let form = reqwest::multipart::Form::new().part("file", part);
        let resp = self
            .send(
                self.req(Method::POST, &self.api("upload_file"))
                    .multipart(form),
            )
            .await?;
        let (v, _) = Self::read_json(resp).await?;
        let url = v
            .get("url")
            .and_then(|u| u.as_str())
            .ok_or_else(|| ProviderError::Protocol("upload yanıtında url yok".into()))?;
        // SPEC 1.4: URL'ler ≈1 saatte expire olabilir → güvenli tarafta 50 dk
        Ok(ProviderAsset {
            url: url.to_string(),
            expires_at: Some(chrono::Utc::now() + chrono::Duration::minutes(50)),
        })
    }

    async fn submit(&self, req: SubmitRequest) -> ProviderResult<SubmitAck> {
        self.require_key()?;
        let url = self.endpoint_url(&req.endpoint);
        let mut rb = self.req(Method::POST, &url).json(&req.input);
        if let Some(w) = &req.webhook_url {
            // Yalnızca `?webhook=` query (S-A2: gövdede webhook_url alanı canlı OpenAPI'de yok).
            rb = rb.query(&[("webhook", w.as_str())]);
        }
        // Not: muapi submit için idempotency anahtarı tanımıyor; çift gönderim ADR-0005 reconcile ile ele alınır.
        let resp = self.send(rb).await?;
        let (v, h) = Self::read_json(resp).await?;
        let id = v
            .get("request_id")
            .or_else(|| v.get("id"))
            .and_then(|i| i.as_str())
            .ok_or_else(|| ProviderError::Protocol("submit yanıtında request_id yok".into()))?;
        let phase =
            parse::phase_from_status(v.get("status").and_then(|s| s.as_str()).unwrap_or("queued"));
        Ok(SubmitAck {
            external_id: id.to_string(),
            phase,
            cost: parse::parse_cost(
                &v,
                hdr(&h, "x-muapi-cost-usd"),
                hdr(&h, "x-muapi-cost-refunded"),
            ),
        })
    }

    async fn poll(&self, external_id: &str) -> ProviderResult<JobSnapshot> {
        self.require_key()?;
        let url = self.api(&format!("predictions/{external_id}/result"));
        let (v, h) = self.get_json(&url).await?;
        Ok(parse::parse_snapshot(
            &v,
            hdr(&h, "x-muapi-cost-usd"),
            hdr(&h, "x-muapi-cost-refunded"),
        ))
    }

    async fn cancel(&self, _external_id: &str) -> ProviderResult<()> {
        // İptal uç noktası kararlı /api/v1 altında değil (`/app/cancel_prediction/{id}`); ADR-0005: bizde iptal.
        Err(ProviderError::Unsupported(
            "muapi iptali desteklenmiyor".into(),
        ))
    }

    async fn delete_media(&self, external_id: &str) -> ProviderResult<()> {
        self.require_key()?;
        let resp = self
            .send(self.req(
                Method::DELETE,
                &self.api(&format!("predictions/{external_id}/media")),
            ))
            .await?;
        Self::read_json(resp).await.map(|_| ())
    }

    async fn account_balance(&self) -> ProviderResult<ProviderBalance> {
        self.require_key()?;
        let (v, h) = self.get_json(&self.api("account/balance")).await?;
        let usd = ["balance_usd", "usd", "balance"]
            .iter()
            .find_map(|k| v.get(*k).and_then(Usd::from_json))
            .or_else(|| hdr(&h, "x-account-balance").and_then(Usd::parse_decimal));
        Ok(ProviderBalance { usd, raw: v })
    }

    fn parse_webhook(
        &self,
        _headers: &http::HeaderMap,
        body: &[u8],
    ) -> ProviderResult<WebhookHint> {
        let v: Value = serde_json::from_slice(body)
            .map_err(|e| ProviderError::Protocol(format!("webhook gövdesi: {e}")))?;
        Ok(WebhookHint {
            external_id: v
                .get("id")
                .or_else(|| v.get("request_id"))
                .and_then(|x| x.as_str())
                .map(String::from),
            status: v.get("status").and_then(|x| x.as_str()).map(String::from),
        })
    }

    fn voice_ops(&self) -> Option<&dyn VoiceOps> {
        Some(self)
    }
    fn llm_ops(&self) -> Option<&dyn LlmOps> {
        Some(self)
    }
}

#[async_trait]
impl VoiceOps for MuapiProvider {
    async fn list_voices(&self) -> ProviderResult<Vec<VoiceInfo>> {
        self.require_key()?;
        let (v, _) = self.get_json(&self.api("suno-voices")).await?;
        let arr = v
            .as_array()
            .cloned()
            .or_else(|| v.get("voices").and_then(|x| x.as_array()).cloned())
            .or_else(|| v.get("items").and_then(|x| x.as_array()).cloned())
            .unwrap_or_default();
        Ok(arr
            .iter()
            .filter_map(|x| {
                let id = x
                    .get("id")
                    .or_else(|| x.get("voice_id"))
                    .or_else(|| x.get("voice_db_id"))
                    .map(|i| {
                        i.as_str()
                            .map(String::from)
                            .unwrap_or_else(|| i.to_string())
                    })?;
                Some(VoiceInfo {
                    id,
                    name: x
                        .get("name")
                        .or_else(|| x.get("voice_name"))
                        .and_then(|n| n.as_str())
                        .unwrap_or("Ses")
                        .to_string(),
                    language: x.get("language").and_then(|n| n.as_str()).map(String::from),
                    preview_url: x
                        .get("preview_url")
                        .or_else(|| x.get("sample_url"))
                        .and_then(|n| n.as_str())
                        .map(String::from),
                    model: Some("suno-voice-clone".into()),
                    cloned: true,
                })
            })
            .collect())
    }

    async fn confirm_clone(&self, external_id: &str) -> ProviderResult<()> {
        self.require_key()?;
        let resp = self
            .send(self.req(
                Method::POST,
                &self.api(&format!("suno-voice-clone/{external_id}/confirm")),
            ))
            .await?;
        Self::read_json(resp).await.map(|_| ())
    }

    async fn delete_voice(&self, voice_id: &str) -> ProviderResult<()> {
        self.require_key()?;
        let resp = self
            .send(self.req(
                Method::DELETE,
                &self.api(&format!("suno-voices/{voice_id}")),
            ))
            .await?;
        Self::read_json(resp).await.map(|_| ())
    }
}

#[async_trait]
impl LlmOps for MuapiProvider {
    async fn complete(&self, req: LlmRequest) -> ProviderResult<LlmResponse> {
        self.require_key()?;
        let body = openai_body(&req, false);
        let resp = self.send(self.llm_req(&body)).await?;
        let (v, h) = Self::read_json(resp).await?;
        let text = v
            .pointer("/choices/0/message/content")
            .and_then(|c| c.as_str())
            .ok_or_else(|| ProviderError::Protocol("LLM yanıtında içerik yok".into()))?;
        Ok(LlmResponse {
            text: text.to_string(),
            cost: hdr(&h, "x-muapi-cost-usd").and_then(Usd::parse_decimal),
        })
    }

    async fn stream(
        &self,
        req: LlmRequest,
    ) -> ProviderResult<BoxStream<'static, ProviderResult<String>>> {
        self.require_key()?;
        let body = openai_body(&req, true);
        let resp = self.send(self.llm_req(&body)).await?;
        if !resp.status().is_success() {
            let st = resp.status();
            let t = resp.text().await.unwrap_or_default();
            return Err(map_status(st, &t));
        }
        let mut bytes = resp.bytes_stream();
        let s = async_stream::stream! {
            let mut buf = String::new();
            'outer: while let Some(chunk) = bytes.next().await {
                let chunk = match chunk { Ok(c) => c, Err(e) => { yield Err(ProviderError::Unavailable(sanitize(&e.to_string()))); break; } };
                buf.push_str(&String::from_utf8_lossy(&chunk));
                while let Some(pos) = buf.find('\n') {
                    let line = buf[..pos].trim().to_string();
                    buf.drain(..=pos);
                    let Some(data) = line.strip_prefix("data:") else { continue };
                    let data = data.trim();
                    if data == "[DONE]" { break 'outer; }
                    if let Ok(v) = serde_json::from_str::<Value>(data) {
                        if let Some(t) = v.pointer("/choices/0/delta/content").and_then(|c| c.as_str()) {
                            if !t.is_empty() { yield Ok(t.to_string()); }
                        }
                    }
                }
            }
        };
        Ok(Box::pin(s))
    }
}

impl MuapiProvider {
    /// OpenAI uyumlu uç nokta: `POST {origin}/v1/chat/completions`. Kimlik: `x-api-key` (+ Bearer).
    fn llm_req(&self, body: &Value) -> RequestBuilder {
        let mut rb = self
            .req(
                Method::POST,
                &format!("{}/v1/chat/completions", self.cfg.origin),
            )
            .json(body);
        if let Some(k) = self.key.read().unwrap().as_ref() {
            rb = rb.bearer_auth(k.expose_secret());
        }
        rb
    }
}

fn openai_body(req: &LlmRequest, stream: bool) -> Value {
    let mut b = json!({"model": req.model, "messages": req.messages, "stream": stream});
    if let Some(t) = req.temperature {
        b["temperature"] = json!(t);
    }
    if let Some(m) = req.max_tokens {
        b["max_tokens"] = json!(m);
    }
    if req.json {
        b["response_format"] = json!({"type": "json_object"});
    }
    b
}
