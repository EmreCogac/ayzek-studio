# ADR-0002: Provider soyutlaması, capability taksonomisi, kanonik parametreler

- Durum: Önerildi · Tarih: 2026-12-02

## Bağlam
SPEC 2.3 `Provider` trait'ini ve capability listesini veriyor. İncelemede trait'in SPEC'in kendi gereksinimlerini karşılamadığı yerler bulundu
(ayrıntı: spec-issues S-C bölümü): sağlayıcı bakiyesi, ses listesi (6.2.4), ses klonlama onayı (`/{request_id}/confirm`), `suno-voices` CRUD,
LLM streaming, model şemasının ayrı çekilmesi (878 ayrı istek). Ayrıca `Money`, `MediaSource`, `SubmitRequest` tanımsız.

## Karar

### 2.1 Trait'i çekirdek + opsiyonel uzantılar olarak böl
```rust
#[async_trait]
pub trait Provider: Send + Sync {
    fn id(&self) -> ProviderId;
    fn capabilities(&self) -> ProviderCapabilities;                 // webhook, cancel{None|Experimental|Stable}, sandbox, llm_stream...
    async fn list_models(&self) -> Result<Vec<ModelSummary>>;       // ucuz, tek istek (SPEC'teki sync_catalog'un 1. yarısı)
    async fn fetch_model(&self, name: &str) -> Result<ModelDescriptor>; // şema dahil (2. yarı); registry değişenler için çağırır
    async fn estimate_cost(&self, m: &ModelRef, input: &Value) -> Result<Estimate>;
    async fn upload(&self, src: MediaSource) -> Result<ProviderAsset>;  // {url, expires_at: Option}
    async fn submit(&self, req: SubmitRequest) -> Result<SubmitAck>;
    async fn poll(&self, external_id: &str) -> Result<JobSnapshot>;
    async fn cancel(&self, external_id: &str) -> Result<()>;        // Unsupported dönebilir
    async fn delete_media(&self, external_id: &str) -> Result<()>;
    async fn account_balance(&self) -> Result<ProviderBalance>;     // SPEC 5 "bakiye izle" için eksikti
    fn parse_webhook(&self, headers: &HeaderMap, body: &[u8]) -> Result<WebhookHint>; // yalnızca ipucu
    // Opsiyonel uzantılar (None = desteklenmiyor):
    fn voice_ops(&self) -> Option<&dyn VoiceOps> { None }           // list_voices, confirm_clone, delete_voice
    fn llm_stream(&self) -> Option<&dyn LlmStream> { None }         // SSE delta akışı
}
```
- `SubmitRequest { model, input: Value /* sağlayıcıya özgü, zaten eşlenmiş */, webhook_url: Option<Url>, idempotency_key }`.
  Kanonik→ham eşleme **sağlayıcı crate'inde değil** `registry::canonical` içinde yapılır (YAML + ad sezgisi); sağlayıcı yalnızca ham girdiyi gönderir.
- `MediaSource = Path(PathBuf) | Bytes(Bytes) | Url(PresignedUrl)`; büyük dosyalar akış olarak gönderilir (50 MB video sınırı).
- Para: `Usd(i64 /* mikro-dolar */)` ve `Credits(i64 /* mili-kredi */)` newtype'ları; **hiçbir yerde `f64` para yok** (ADR-0007).
- `ProviderCapabilities.sandbox` true ise test key'i ile çalışma modu açılabilir.

### 2.2 Capability = düz enum + özellik (trait) alanları
SPEC `ImageToVideo { first_frame, last_frame }` gibi veri taşıyan varyantlar öneriyor; bunlar `text[]` olarak saklanıp sorgulanamaz.
- `Capability` **düz enum** (`text_to_image`, `image_to_video`, `talking_avatar`, …; SPEC listesi aynen), DB'de `text[]` + GIN indeks.
- Ek özellikler `capability_traits jsonb`: `{ "first_frame": true, "last_frame": true, "audio_seconds": {"min":2,"max":60}, "max_reference_images": 4, "streaming": true }`.
  Değerler şemadan (`maxItems`, `last_image` varlığı) türetilir, YAML ile ezilir (ör. heygen ses süresi şemada yok).
- Bir model birden çok capability taşıyabilir (ör. `grok-imagine-video-1-5-image-to-video` → `image_to_video` + `last_frame`).

### 2.3 Kanonik parametreler ve eşleme
- Kanonik alanlar SPEC'teki gibi: `prompt, negative_prompt, image, images[], last_frame, video, audio, aspect_ratio, resolution, duration_s, seed, generate_audio`.
- **878 model için elle eşleme imkansız** → eşleme *kural tabanlı*: (1) alan adı sözlüğü (`image_url|images_list|image→image/images`, `last_image→last_frame`, `audio_url→audio`, `video_url→video`, `duration→duration_s`),
  (2) `field` ipucu (`"image"`, `"audio"`...), (3) aile/model bazlı YAML override (`config/model-overrides/*.yml`).
  Canlı veri bunun gerekli olduğunu gösteriyor: Grok 1.0 `images_list` + `mode`; Grok 1.5 `image_url` + `last_image` + `generate_audio`; Veo 3.1 `image_url` + `last_image`.
- Eşlenmeyen alanlar `raw` altında şemaya göre aynen geçer. `jobs.input = { "canonical": {...}, "raw": {...} }`.
- **Şema güdümlü formdan gelen girdi doğrudan `raw`'dur**; kanonik yalnızca üst seviye akışlar (avatar, editör, "son kareden devam") içindir.
  "Son kareden devam et" bir asset'i forma koyarken hedef alanı bulmak için `canonical_role` (örn. `image` rolündeki ilk alan) kullanılır (ADR-0010).

### 2.4 Sağlayıcı kaydı
`app` başlangıçta provider'ları bir `ProviderRegistry`'ye (`HashMap<ProviderId, Arc<dyn Provider>>`) ekler; `jobs` yalnızca bu haritayı görür.
Yeni sağlayıcı = yeni `crates/providers/<ad>` + `app`'te bir satır + (gerekirse) YAML override'ları.

## Alternatifler
- SPEC'teki tek büyük trait: opsiyonel işlemler için `Unsupported` döner ama arayüz şişer, ses/LLM için yer yok. Reddedildi.
- Kanonik alanları her sağlayıcı crate'inde eşlemek: yeni sağlayıcıda tekrar iş; fallback routing'de aynı kanonik girdinin iki sağlayıcıya gitmesini zorlaştırır. Reddedildi.

## Sonuçlar
+ Fallback routing mümkün (aynı kanonik girdi farklı sağlayıcıya eşlenir).
− Eşleme kuralları regresyona açık → **sözleşme testi** (ADR-0016): eşlemede kullanılan alanlar canlı şemadan kaybolursa CI kırılır.
− Kanonik eşleme hatalı olursa sessizce yanlış alan gönderilir → eşleme sonucu job kaydına yazılır, UI'da "gönderilen ham girdi" görünür.

## Doğrulanacaklar
- `async_trait` yerine yerel `async fn in trait` + `dyn` uyumu (dyn-safe değil); `async_trait` ile devam, ileride değerlendirilir.
- `suno-voices` ve `confirm` uçlarının gerçek yanıtları (sandbox key ile; Faz 3).
