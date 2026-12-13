// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Test için sahte sağlayıcı: programlanabilir senaryolar, gömülü medya sunucusu, tam katalog + şema.
//! Hiçbir dış ağa çıkmaz; yalnızca 127.0.0.1 üzerinde kendi medya sunucusunu açar.
mod catalog;

use async_trait::async_trait;
use ayzek_core::provider::*;
use ayzek_core::{ProviderError, Usd};
use bytes::Bytes;
use futures::stream::BoxStream;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub use catalog::mock_models;

/// Programlanabilir davranış.
#[derive(Clone, Default)]
pub struct Scenario {
    /// Tamamlanmadan önce `poll`'un kaç kez "running" döneceği.
    pub poll_delay: u32,
    /// Bu modeller sağlayıcıda `failed` ile biter.
    pub fail_models: HashSet<String>,
    /// `submit` bu hatayla döner (fallback testleri). Model bazlı: `submit_errors`.
    pub submit_error: Option<ProviderError>,
    pub submit_errors: HashMap<String, ProviderError>,
    /// `poll` bu hatayı döner (geçici ağ hatası).
    pub poll_error: Option<ProviderError>,
    /// Gerçek maliyet = tahmin × bu çarpan (varsayılan 1.0).
    pub actual_cost_factor: Option<f64>,
    pub refunded: bool,
    pub estimate_unavailable: bool,
    /// Moderasyon modelinin sonucu (`nsfw`).
    pub flag_nsfw: bool,
    /// Ses klon modeli onay bekler.
    pub clone_needs_confirm: bool,
    pub llm_reply: Option<String>,
    /// Submit çağrısı ack dönmeden önce yapılacak gecikme (ms).
    pub submit_delay_ms: u64,
}

struct MockJob {
    model: String,
    input: Value,
    polls: u32,
    cancelled: bool,
    confirmed: bool,
    cost: Usd,
}

struct Inner {
    id: String,
    scenario: Mutex<Scenario>,
    jobs: Mutex<HashMap<String, MockJob>>,
    submits: Mutex<Vec<SubmitRequest>>,
    uploads: Mutex<Vec<(String, Bytes)>>,
    deleted_media: Mutex<Vec<String>>,
    deleted_voices: Mutex<Vec<String>>,
    estimate_calls: Mutex<u32>,
    base_url: String,
    dir: PathBuf,
    _tmp: tempfile::TempDir,
}

#[derive(Clone)]
pub struct MockProvider {
    inner: Arc<Inner>,
}

impl MockProvider {
    /// Medya sunucusunu ve örnek dosyaları hazırlar (ffmpeg gerekir).
    pub async fn start(id: &str) -> MockProvider {
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path().to_path_buf();
        ayzek_media::testgen::gen_image(&dir.join("image.png"), 320, 180)
            .await
            .expect("image");
        ayzek_media::testgen::gen_video(&dir.join("video.mp4"), 2.0, 320, 180, 30, true)
            .await
            .expect("video");
        ayzek_media::testgen::gen_video(&dir.join("video_silent.mp4"), 2.0, 180, 320, 30, false)
            .await
            .expect("video");
        ayzek_media::testgen::gen_audio(&dir.join("audio.wav"), 3.0)
            .await
            .expect("audio");

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr: SocketAddr = listener.local_addr().unwrap();
        let serve_dir = dir.clone();
        let app = axum::Router::new().route(
            "/media/{name}",
            axum::routing::get(
                move |axum::extract::Path(name): axum::extract::Path<String>| {
                    let dir = serve_dir.clone();
                    async move { serve_media(dir, name).await }
                },
            ),
        );
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        MockProvider {
            inner: Arc::new(Inner {
                id: id.to_string(),
                scenario: Mutex::new(Scenario::default()),
                jobs: Mutex::new(HashMap::new()),
                submits: Mutex::new(Vec::new()),
                uploads: Mutex::new(Vec::new()),
                deleted_media: Mutex::new(Vec::new()),
                deleted_voices: Mutex::new(Vec::new()),
                estimate_calls: Mutex::new(0),
                base_url: format!("http://{addr}"),
                dir,
                _tmp: tmp,
            }),
        }
    }

    pub fn set_scenario(&self, f: impl FnOnce(&mut Scenario)) {
        f(&mut self.inner.scenario.lock().unwrap());
    }
    /// `127.0.0.1:port` (SSRF izin listesi için).
    pub fn host_port(&self) -> String {
        self.inner
            .base_url
            .trim_start_matches("http://")
            .to_string()
    }
    pub fn media_url(&self, name: &str) -> String {
        format!("{}/media/{}", self.inner.base_url, name)
    }
    pub fn sample_path(&self, name: &str) -> PathBuf {
        self.inner.dir.join(name)
    }
    pub fn sample_bytes(&self, name: &str) -> Bytes {
        Bytes::from(std::fs::read(self.inner.dir.join(name)).expect("örnek dosya"))
    }
    pub fn submits(&self) -> Vec<SubmitRequest> {
        self.inner.submits.lock().unwrap().clone()
    }
    pub fn upload_count(&self) -> usize {
        self.inner.uploads.lock().unwrap().len()
    }
    pub fn deleted_media(&self) -> Vec<String> {
        self.inner.deleted_media.lock().unwrap().clone()
    }
    pub fn deleted_voices(&self) -> Vec<String> {
        self.inner.deleted_voices.lock().unwrap().clone()
    }
    pub fn estimate_calls(&self) -> u32 {
        *self.inner.estimate_calls.lock().unwrap()
    }
    fn scenario(&self) -> Scenario {
        self.inner.scenario.lock().unwrap().clone()
    }

    fn estimate_usd(model: &str, input: &Value) -> Usd {
        let dur = input
            .get("duration")
            .and_then(|d| d.as_f64())
            .unwrap_or(5.0);
        match model {
            "mock-i2v" => Usd::from_f64(0.02 * dur),
            "mock-i2v-legacy" | "mock-reference-to-video" => Usd::from_f64(0.03 * dur),
            "mock-extend" => Usd::from_f64(0.05),
            "mock-talking-avatar" => Usd::from_f64(0.5),
            "mock-lipsync" | "mock-video-translate" => Usd::from_f64(0.2),
            "mock-t2i" | "mock-character-reference" => Usd::from_f64(0.01),
            "mock-tts" => Usd::from_f64(
                0.002
                    * (input
                        .get("text")
                        .and_then(|t| t.as_str())
                        .map(|t| t.len())
                        .unwrap_or(10) as f64
                        / 100.0)
                        .max(0.1),
            ),
            "mock-voice-clone" => Usd::from_f64(0.1),
            "mock-lora-train" => Usd::from_f64(2.0),
            _ => Usd::from_f64(0.001),
        }
    }

    /// (çıktı URL'leri, metin çıktısı)
    fn outputs_for(&self, job: &MockJob) -> (Vec<String>, Option<String>) {
        let s = self.scenario();
        match job.model.as_str() {
            "mock-t2i" | "mock-character-reference" => (vec![self.media_url("image.png")], None),
            "mock-i2v"
            | "mock-i2v-legacy"
            | "mock-reference-to-video"
            | "mock-extend"
            | "mock-lipsync"
            | "mock-video-translate"
            | "mock-talking-avatar" => {
                let portrait =
                    job.input.get("aspect_ratio").and_then(|a| a.as_str()) == Some("9:16");
                (
                    vec![self.media_url(if portrait {
                        "video_silent.mp4"
                    } else {
                        "video.mp4"
                    })],
                    None,
                )
            }
            "mock-tts" => {
                let chars = job
                    .input
                    .get("text")
                    .and_then(|t| t.as_str())
                    .map(|t| t.chars().count())
                    .unwrap_or(14);
                let ms = ((chars as f64 / 14.0) * 1000.0).clamp(500.0, 300_000.0) as u64;
                (vec![self.media_url(&format!("tts_{ms}.wav"))], None)
            }
            "mock-voice-clone" => (vec![], Some(format!("voice_{}", job.cost.micro()))),
            "mock-whisper" => (vec![], Some("merhaba bu bir deneme metnidir".to_string())),
            "mock-lora-train" => (vec![], Some("lora:mock-weights-1".to_string())),
            "mock-moderate-image" | "mock-moderate-text" | "mock-moderate-video" => {
                (vec![], Some(json!({"nsfw": s.flag_nsfw}).to_string()))
            }
            "mock-llm" => (vec![], Some(s.llm_reply.unwrap_or_else(|| "MOCK".into()))),
            _ => (vec![], None),
        }
    }
}

async fn serve_media(dir: PathBuf, name: String) -> axum::response::Response {
    use axum::response::IntoResponse;
    if name.contains('/') || name.contains('\\') || name.contains("..") {
        return axum::http::StatusCode::BAD_REQUEST.into_response();
    }
    let path = dir.join(&name);
    if !path.exists() {
        if let Some(ms) = name
            .strip_prefix("tts_")
            .and_then(|r| r.strip_suffix(".wav"))
            .and_then(|m| m.parse::<u64>().ok())
        {
            if ayzek_media::testgen::gen_audio(&path, ms as f64 / 1000.0)
                .await
                .is_err()
            {
                return axum::http::StatusCode::INTERNAL_SERVER_ERROR.into_response();
            }
        } else {
            return axum::http::StatusCode::NOT_FOUND.into_response();
        }
    }
    match tokio::fs::read(&path).await {
        Ok(b) => b.into_response(),
        Err(_) => axum::http::StatusCode::NOT_FOUND.into_response(),
    }
}

#[async_trait]
impl Provider for MockProvider {
    fn id(&self) -> &str {
        &self.inner.id
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            webhook: true,
            cancel: CancelSupport::Stable,
            sandbox: true,
            llm: true,
            llm_stream: true,
            voices: true,
        }
    }

    async fn list_models(&self) -> ProviderResult<Vec<ModelSummary>> {
        Ok(catalog::mock_models()
            .into_iter()
            .map(|m| m.summary)
            .collect())
    }

    async fn fetch_model(&self, name: &str) -> ProviderResult<ModelDescriptor> {
        catalog::mock_models()
            .into_iter()
            .find(|m| m.summary.name == name)
            .ok_or_else(|| ProviderError::InvalidInput(format!("model yok: {name}")))
    }

    async fn quality_hints(&self) -> ProviderResult<HashMap<String, String>> {
        Ok([
            ("mock-i2v".to_string(), "balanced".to_string()),
            ("mock-t2i".to_string(), "fast".to_string()),
        ]
        .into())
    }

    async fn estimate_cost(&self, model: &str, input: &Value) -> ProviderResult<Estimate> {
        *self.inner.estimate_calls.lock().unwrap() += 1;
        if self.scenario().estimate_unavailable {
            return Err(ProviderError::Unavailable("estimate kapalı".into()));
        }
        Ok(Estimate {
            usd: Self::estimate_usd(model, input),
            source: EstimateSource::EstimateEndpoint,
        })
    }

    async fn upload(&self, src: MediaSource) -> ProviderResult<ProviderAsset> {
        let id = uuid::Uuid::new_v4();
        let url = format!("{}/uploads/{id}/{}", self.inner.base_url, src.filename);
        self.inner
            .uploads
            .lock()
            .unwrap()
            .push((url.clone(), src.data));
        Ok(ProviderAsset {
            url,
            expires_at: Some(chrono::Utc::now() + chrono::Duration::hours(1)),
        })
    }

    async fn submit(&self, req: SubmitRequest) -> ProviderResult<SubmitAck> {
        let s = self.scenario();
        if s.submit_delay_ms > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(s.submit_delay_ms)).await;
        }
        if let Some(e) = s
            .submit_errors
            .get(&req.model)
            .cloned()
            .or(s.submit_error.clone())
        {
            return Err(e);
        }
        let cost = Self::estimate_usd(&req.model, &req.input);
        let id = format!("mock-{}", uuid::Uuid::new_v4().simple());
        self.inner.jobs.lock().unwrap().insert(
            id.clone(),
            MockJob {
                model: req.model.clone(),
                input: req.input.clone(),
                polls: 0,
                cancelled: false,
                confirmed: false,
                cost,
            },
        );
        self.inner.submits.lock().unwrap().push(req);
        Ok(SubmitAck {
            external_id: id,
            phase: ProviderPhase::Queued,
            cost: Some(ProviderCost {
                amount_usd: Some(cost),
                refunded: false,
                raw: json!({}),
            }),
        })
    }

    async fn poll(&self, external_id: &str) -> ProviderResult<JobSnapshot> {
        let s = self.scenario();
        if let Some(e) = s.poll_error.clone() {
            return Err(e);
        }
        let (outputs, text, phase, error, cost) = {
            let mut jobs = self.inner.jobs.lock().unwrap();
            let job = jobs.get_mut(external_id).ok_or_else(|| {
                ProviderError::InvalidInput(format!("bilinmeyen job: {external_id}"))
            })?;
            job.polls += 1;
            if job.cancelled {
                (vec![], None, ProviderPhase::Cancelled, None, None)
            } else if s.fail_models.contains(&job.model) {
                (
                    vec![],
                    None,
                    ProviderPhase::Failed,
                    Some("mock: üretim başarısız".to_string()),
                    Some(ProviderCost {
                        amount_usd: Some(Usd::ZERO),
                        refunded: true,
                        raw: json!({}),
                    }),
                )
            } else if job.polls <= s.poll_delay
                || (job.model == "mock-voice-clone" && s.clone_needs_confirm && !job.confirmed)
            {
                (
                    vec![],
                    None,
                    if job.polls == 1 {
                        ProviderPhase::Queued
                    } else {
                        ProviderPhase::Running
                    },
                    None,
                    None,
                )
            } else {
                let (o, t) = self.outputs_for(job);
                let mut usd = job.cost;
                if let Some(f) = s.actual_cost_factor {
                    usd = Usd((usd.micro() as f64 * f).round() as i64);
                }
                (
                    o,
                    t,
                    ProviderPhase::Completed,
                    None,
                    Some(ProviderCost {
                        amount_usd: Some(usd),
                        refunded: s.refunded,
                        raw: json!({}),
                    }),
                )
            }
        };
        let nsfw = if phase == ProviderPhase::Completed && s.flag_nsfw {
            Some(true)
        } else {
            None
        };
        Ok(JobSnapshot {
            phase,
            outputs,
            text,
            cost,
            error,
            nsfw,
            raw: json!({"id": external_id}),
        })
    }

    async fn cancel(&self, external_id: &str) -> ProviderResult<()> {
        if let Some(j) = self.inner.jobs.lock().unwrap().get_mut(external_id) {
            j.cancelled = true;
        }
        Ok(())
    }

    async fn delete_media(&self, external_id: &str) -> ProviderResult<()> {
        self.inner
            .deleted_media
            .lock()
            .unwrap()
            .push(external_id.to_string());
        Ok(())
    }

    async fn account_balance(&self) -> ProviderResult<ProviderBalance> {
        Ok(ProviderBalance {
            usd: Some(Usd::from_f64(42.0)),
            raw: json!({}),
        })
    }

    fn parse_webhook(
        &self,
        _headers: &http::HeaderMap,
        body: &[u8],
    ) -> ProviderResult<WebhookHint> {
        let v: Value =
            serde_json::from_slice(body).map_err(|e| ProviderError::Protocol(e.to_string()))?;
        Ok(WebhookHint {
            external_id: v.get("id").and_then(|x| x.as_str()).map(String::from),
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
impl VoiceOps for MockProvider {
    async fn list_voices(&self) -> ProviderResult<Vec<VoiceInfo>> {
        Ok(vec![
            VoiceInfo {
                id: "mock-voice-tr-1".into(),
                name: "Ayşe (TR)".into(),
                language: Some("tr".into()),
                preview_url: Some(self.media_url("audio.wav")),
                model: Some("mock-tts".into()),
                cloned: false,
            },
            VoiceInfo {
                id: "mock-voice-en-1".into(),
                name: "Emma (EN)".into(),
                language: Some("en".into()),
                preview_url: Some(self.media_url("audio.wav")),
                model: Some("mock-tts".into()),
                cloned: false,
            },
        ])
    }
    async fn confirm_clone(&self, external_id: &str) -> ProviderResult<()> {
        match self.inner.jobs.lock().unwrap().get_mut(external_id) {
            Some(j) => {
                j.confirmed = true;
                Ok(())
            }
            None => Err(ProviderError::InvalidInput("bilinmeyen klon job'ı".into())),
        }
    }
    async fn delete_voice(&self, voice_id: &str) -> ProviderResult<()> {
        self.inner
            .deleted_voices
            .lock()
            .unwrap()
            .push(voice_id.to_string());
        Ok(())
    }
}

#[async_trait]
impl LlmOps for MockProvider {
    async fn complete(&self, req: LlmRequest) -> ProviderResult<LlmResponse> {
        if let Some(e) = self.scenario().submit_error {
            return Err(e);
        }
        let reply = self.scenario().llm_reply.unwrap_or_else(|| {
            format!(
                "MOCK: {}",
                req.messages
                    .last()
                    .map(|m| m.content.as_str())
                    .unwrap_or("")
            )
        });
        Ok(LlmResponse {
            text: reply,
            cost: Some(Usd::from_f64(0.001)),
        })
    }
    async fn stream(
        &self,
        req: LlmRequest,
    ) -> ProviderResult<BoxStream<'static, ProviderResult<String>>> {
        let full = self.complete(req).await?.text;
        let parts: Vec<ProviderResult<String>> = full
            .split_inclusive(' ')
            .map(|s| Ok(s.to_string()))
            .collect();
        Ok(Box::pin(futures::stream::iter(parts)))
    }
}
