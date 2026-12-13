# GÖREV: AI Medya Üretim Platformunu Rust ile Sıfırdan Yaz (Sağlayıcı-Bağımsız, Avatar Odaklı)

## 0. Bağlam ve hedef

Şu an elimde muapi.ai üzerinden AI video/görsel üreten bir web paneli var. Kullanıcı prompt ve görsel veriyor, tek klip üretiliyor, "Geçmiş" listesinde duruyor. Bu projeyi **Rust ile sıfırdan** yeniden yazmanı istiyorum. Hedefler:

1. **Sağlayıcı-bağımsız mimari:** İlk sağlayıcı muapi.ai olacak. Yakında başka API'ler de eklenecek (fal.ai, Replicate, doğrudan xAI/Kling/Google vb.). Hiçbir iş mantığı muapi'ye bağımlı olmayacak. Yeni sağlayıcı eklemek tek bir crate/modül yazmak demek olmalı.
2. **muapi'nin tüm model kataloğunu desteklemek:** Modelleri elle kodlama. Katalog ve şemalar API'den çekilip **şema güdümlü (schema-driven)** formlarla otomatik desteklensin. Yeni model çıktığında kod değişmeden panelde görünsün.
3. **Avatar oluşturma birinci sınıf özellik olacak:** Tutarlı karakter, ses, konuşan avatar videosu, avatarın sahnelerde kullanılması (detaylar 6. bölümde).
4. **Sahne editörü:** Klipleri birleştirme, geçiş efektleri ve "son kareden devam et" (detaylar 7. bölümde).
5. Çok kiracılı (multi-tenant), kendi kredi/fiyatlandırma sistemi olan, müşterilere satılabilir bir ürün.

Başlamadan önce **mevcut eski projeyi oku**: hangi ekranlar ve akışlar var, kullanıcı ne yapabiliyor. UX'te korunması gerekenleri listele. Kod taşınmayacak, davranış taşınacak.

---

## 1. muapi.ai API analizi (Aralık 2026 itibarıyla incelendi; uygulamadan önce canlı dokümandan doğrula)

### 1.1 Temel
- Base URL: `https://api.muapi.ai/api/v1`
- Kimlik doğrulama: `x-api-key: <key>` header. Alternatif: OAuth2 `client_credentials` (`POST /oauth/token`, 1 saat geçerli token, scope'lar: `generate:write`, `generate:read`, `files:write`, `account:read`, `keys:manage`). Token ile `Authorization: Bearer`.
- **Sandbox (test) key:** `is_test: true` ile oluşturulan key'ler kredi harcamaz, anında mock çıktı döner (modelin örnek medyası). Geliştirme ve entegrasyon testlerinde bunu kullan.
- Makine tarafından okunabilir spec: `GET https://api.muapi.ai/openapi.json` (yaklaşık 1.386 path).

### 1.2 Üretim akışı (tüm modeller asenkron)
- `POST /api/v1/{endpoint}` + modele özel JSON body → `{ request_id, status, cost }`
- `GET /api/v1/predictions/{request_id}/result` → `{ id, status, outputs: [url...], cost, error? }`
- Status değerleri: `queued | pending | processing | completed | failed | cancelled`
- `cost` objesi: `amount_usd`, `amount_credits`, `bonus_credits_used`, `refunded`. Aynı bilgi header'larda da var: `X-MuAPI-Cost-USD`, `X-MuAPI-Cost-Credits`, `X-MuAPI-Cost-Refunded`, `X-Account-Balance`.
- `DELETE /api/v1/predictions/{id}/media`: sağlayıcıdaki medyayı sil (gizlilik için kullan).
- `GET /api/v1/history`: cursor tabanlı geçmiş.

### 1.3 Webhook
- Endpoint'e `?webhook=https://...` query parametresi eklenir (bazı şemalarda body'de `webhook_url` alanı da var).
- Payload: `{ id, status, outputs, urls.get, has_nsfw_contents, error, executionTime, timings }`
- Başarısız teslimatta exponential backoff ile 3 kez tekrar deneniyor.
- **İmza yok.** Bu yüzden: webhook URL'ine job'a özel, tahmin edilemez bir token koy. Webhook gelince sonucu **her zaman** `GET /predictions/{id}/result` ile API'den yeniden çekip doğrula, payload'a körü körüne güvenme. Webhook gelmezse fallback poller devreye girsin.

### 1.4 Dosya yükleme
- `POST /api/v1/upload_file` (multipart, `file`) → `{ url }`. Limitler: görsel 10 MB, video 50 MB, diğer 10 MB.
- `GET /api/v1/get_upload_url`: presigned S3 URL (büyük dosyalar için).
- Yükleme ücretsiz ama bakiye > 0 olmalı. **URL'ler yaklaşık 1 saatte expire olabiliyor.** Kalıcı depolama bizim sorumluluğumuzda (bkz. 8. bölüm).

### 1.5 Model kataloğu (şema güdümlü sistemin temeli)
- `GET /api/v1/models` (filtre: `category`, `family`, `group_of`) → 878 model. Her kayıtta: `name`, `description`, `category`, `family`, `group_of`, `cost`, `dynamic_pricing`, `cost_strategy`, `endpoint`, `input_fields`, `required_fields`, `estimate_endpoint`, `is_enabled`, `is_coming_soon`, `sale`.
- Kategoriler: Text to Image (85), Image to Image (91), Text to Video (124), Image to Video (209), Video to Video (93), Audio to Video (17), Text to Audio (29), Audio to Audio, Video to Audio, Text to Text / LLM (172), Image to 3D, Text to 3D, Lora Support, Training (13), other.
- `GET /api/v1/models/{name}` → ek olarak `input_schema` ve `output_schema`. Input şemasında UI için doğrudan kullanılabilecek alanlar var:
  - `x-order-properties`: alan sırası
  - her property'de `title`, `description`, `type`, `enum`, `default`, `examples`, `maxItems`
  - `field` ipucu: `"audio"`, `"video"`, `"images_list"` vb. Bu, dosya yükleme widget'ını seçmek için kullanılacak.
- `POST /api/v1/models/{name}/estimate-cost`: aynı body ile **gerçek fiyat teklifi** (süre/çözünürlük gibi dinamik fiyatlı modeller dahil). Üretimden önce kullanıcıya fiyatı göstermek için bunu kullan.
- OpenAPI'de her operasyonun açıklaması `Action / Input / Output / Use for` formatında, özetinde kalite katmanı var: `best | balanced | fast | budget`. Bunları katalogda filtre ve rozet olarak kullan.

### 1.6 Önemli model aileleri (örnek; listeyi koda gömme)
- **Grok Imagine Video 1.5 image-to-video:** `image_url` (zorunlu), **`last_image` (son kare desteği var)**, `aspect_ratio` (16:9, 9:16, 1:1, 4:3, 3:4, 3:2, 2:3, 21:9, 5:2), `resolution` (480p/720p/1080p, varsayılan 480p), `duration` (1–15, varsayılan 8), `generate_audio`. Ayrıca `grok-imagine-extend` (video uzatma) ve `...reference-to-video` var.
- **Avatar (talking head):** `heygen-avatar-6` / `-turbo` (fotoğraf, karakter videosu ya da public avatar; 2–60 sn ses veya metin + voice; 1080p/2K), `omnihuman-2-0` / `1-5` (portre + 4–300 sn ses), `kling-v2-avatar-pro/standard`, `kling-v1-avatar-*`.
- **Lipsync:** `sync-lipsync`, `latentsync-video`, `creatify-lipsync`, `veed-lipsync`, `ltx-2.3-lipsync`, `volcengine-video-to-video-lip-sync`, `heygen-video-translate`.
- **Karakter/referans tutarlılığı:** `ideogram-character`, `hf-soul-image-to-image`, `midjourney-v7-omni-reference`, `minimax-01-subject-reference`, `gemini-omni-character`, `vidu-q2-reference-to-image`, LoRA eğitimi (`flux-*-style-lora-trainer` vb.) ve LoRA ile üretim (`*-lora` endpoint'leri).
- **Referanslı video:** `kling-o1-reference-to-video`, `kling-4.0-reference-to-video`, `seedance-2.x-omni-reference*`, `veo3.1-reference-to-video`, `vidu-q4-reference-to-video`, `wan3.0-reference-to-video`, `grok-imagine-video-1-5-reference-to-video`, `openai-sora-2-pro-characters`.
- **Ses:** TTS (`elevenlabs-v4*`, `minimax-speech-2.6-hd/turbo`, `gemini-*-tts`, `seed-tts-3.0`, `fish-s2-1-pro`), ses klonlama (`minimax-voice-clone`; `suno-voice-clone` + `/{request_id}/confirm` onay adımı + `suno-voices` CRUD), müzik (`suno-*`, `lyria-3*`, `minimax-music-3.0`), SFX (`mmaudio-v2`, `seed-audio-1.5-*`), dublaj/çeviri, stem ayırma, `elevenlabs-text-to-dialogue-v3`.
- **Yardımcılar:** `generate_video_prompt`, `generate_video_scene_prompts`, `ai-captions`, `openai-whisper`, `autocrop`, `moderate-image/video/text`, face swap (`ai-image-face-swap`, `ai-video-face-swap`), `ai-product-shot`, `ai-product-photography`.
- **LLM:** çok sayıda (`gemini-*`, `claude-*`, `gpt-*`, `deepseek-*`, `grok-4-*`). SSE streaming: `/.../stream` (OpenAI benzeri delta formatı, `data: [DONE]`). Ayrıca OpenAI-compatible endpoint var.
- **Platform özellikleri (sonraki fazlar):** Storyboard projeleri (script → library/karakter → shot → PDF), Workflow (DAG, node schemas, api-execute), Agents, Social publish (YouTube/TikTok/Instagram/Facebook/LinkedIn/X/Threads/Pinterest), 3D (Tripo, Meshy), Sandbox makineleri.

---

## 2. Mimari

### 2.1 Teknoloji
- **Backend:** Rust (stable), `tokio`, `axum`, `tower-http`, `sqlx` + PostgreSQL, `reqwest` (rustls), `serde`/`serde_json`, `jsonschema` (doğrulama), `utoipa` (kendi OpenAPI'miz), `tracing` + `tracing-subscriber`, `thiserror`/`anyhow`, `secrecy`, `argon2`, `jsonwebtoken`, `aes-gcm` (sağlayıcı key şifreleme), `object_store` veya `aws-sdk-s3` (MinIO/S3), `ffmpeg` (`tokio::process` ile, argüman listesi; shell string asla).
- **Kuyruk:** Postgres tabanlı job kuyruğu (`FOR UPDATE SKIP LOCKED`) ya da `apalis`. Redis zorunlu olmasın.
- **Frontend:** React + TypeScript SPA (Vite). API client'ı `utoipa` OpenAPI'sinden tip güvenli üret. Backend statik dosyaları servis edebilsin. Ayrı bir karar olarak Leptos'u değerlendir ama varsayılan React.
- **Dağıtım:** Docker Compose (app, worker, postgres, minio). Hedef bir Ubuntu Server ev sunucusu. Tek binary, `--role api|worker|all` ile çalışsın.

### 2.2 Cargo workspace
```
crates/
  core/          # domain tipleri, Capability taksonomisi, Provider trait, hata tipleri
  registry/      # model katalog senkronizasyonu, şema saklama/versiyonlama, normalize
  providers/
    muapi/       # ilk sağlayıcı implementasyonu
    mock/        # testler için sahte sağlayıcı
  jobs/          # kuyruk, worker, poller, webhook işleme, retry/timeout
  storage/       # S3/MinIO/yerel; medya aynalama, thumbnail, ffprobe metadata
  media/         # ffmpeg pipeline: normalize, birleştirme, xfade, son kare, ses miksi
  billing/       # cüzdan, rezervasyon/yakalama/iade, model fiyat çarpanları, ledger
  avatar/        # avatar domain'i ve orkestrasyon akışları
  api/           # axum router, auth, DTO'lar, OpenAPI
  app/           # main binary, config, migration
web/             # React frontend
```

### 2.3 Provider soyutlaması (en kritik kısım)
```rust
#[async_trait]
pub trait Provider: Send + Sync {
    fn id(&self) -> ProviderId;
    async fn sync_catalog(&self) -> Result<Vec<ModelDescriptor>>;          // katalog + şema
    async fn estimate_cost(&self, model: &ModelRef, input: &Value) -> Result<Money>;
    async fn upload(&self, file: MediaSource) -> Result<ProviderAssetUrl>;
    async fn submit(&self, req: SubmitRequest) -> Result<SubmitAck>;       // request_id + ilk maliyet
    async fn poll(&self, external_id: &str) -> Result<JobSnapshot>;
    async fn cancel(&self, external_id: &str) -> Result<()>;               // desteklemiyorsa Unsupported
    async fn delete_media(&self, external_id: &str) -> Result<()>;
    fn parse_webhook(&self, headers: &HeaderMap, body: &[u8]) -> Result<WebhookHint>; // sadece ipucu; doğrulama poll ile
    fn capabilities(&self) -> ProviderCapabilities;                         // webhook, cancel, streaming, sandbox...
}
```
- **Capability taksonomisi** (sağlayıcıdan bağımsız, iç dil): `TextToImage`, `ImageEdit`, `ImageReference`, `Upscale`, `BackgroundRemove`, `FaceSwap`, `TextToVideo`, `ImageToVideo { first_frame, last_frame }`, `ReferenceToVideo`, `VideoExtend`, `VideoEdit`, `Lipsync`, `TalkingAvatar`, `Tts`, `VoiceClone`, `Music`, `Sfx`, `SpeechToText`, `Dubbing`, `ThreeD`, `Llm { streaming }`, `LoraTraining`, `Moderation`.
- `registry`, sağlayıcı modellerini bu capability'lere eşlesin. Eşleme; kategori, input alanları (`last_image` varsa last_frame=true, `audio_url` + `image_url` ise TalkingAvatar adayı vb.) ve elle tutulan küçük bir override tablosu (YAML) ile yapılsın.
- **Kanonik parametreler:** `prompt`, `negative_prompt`, `image`, `images[]`, `last_frame`, `video`, `audio`, `aspect_ratio`, `resolution`, `duration_s`, `seed`, `generate_audio`. Her sağlayıcı modeli için kanonik ↔ sağlayıcı alan eşlemesi tutulur. Eşlenmeyen alanlar **raw passthrough** ile şemaya göre gönderilir. Böylece hem üst seviye akışlar (avatar, sahne editörü) sağlayıcıdan bağımsız çalışır hem de her modelin tüm parametreleri kullanılabilir.
- Aynı capability için birden fazla sağlayıcı/model olduğunda **routing politikası** olsun: varsayılan model, kalite katmanı (best/balanced/fast/budget), fiyat tavanı, fallback sırası (bir sağlayıcı hata verirse sıradakine geç).

### 2.4 Model registry
- Worker'da periyodik job (ör. 6 saatte bir) + admin panelden "şimdi senkronize et". `GET /models` ile listele, değişenler için `GET /models/{name}` ile şemayı çek.
- DB: `provider_models` (sağlayıcı, isim, kategori, aile, kalite katmanı, fiyat bilgisi, enabled, coming_soon, `schema_hash`), `model_schema_versions` (input/output şeması JSON, sürüm, tarih). Şema değiştiğinde yeni sürüm kaydet ve diff'i logla.
- Kaldırılan veya kapanan modeller silinmesin, `disabled` işaretlensin. Geçmiş kayıtlar bozulmasın.
- Admin: modeli gizle/göster, görünen ad, kategori düzeltme, varsayılan yap, fiyat çarpanı.

### 2.5 Şema güdümlü form ve doğrulama
- Frontend, `input_schema`'dan formu otomatik üretsin: `x-order-properties` sırası, `title`/`description` etiket ve ipucu olarak, `enum` → select/segment, `boolean` → toggle, `integer`/`number` → slider + input (min/max varsa), `array` + `maxItems` → çoklu yükleme, `field` ipucu → doğru medya widget'ı (görsel/video/ses yükleyici, geçmişten seçme, kamera, mikrofon kaydı). `examples` placeholder olsun. `default` değerler önceden dolu gelsin.
- Popüler modeller için isteğe bağlı **UI override** (YAML): alanları grupla ("Gelişmiş" altına al), etiketleri Türkçeleştir.
- Sunucu tarafında `jsonschema` ile doğrula, sonra medya alanlarını sağlayıcıya yükle (bizim storage'daki dosyayı `upload` ile sağlayıcı URL'ine çevir), sonra submit et.
- Form değiştikçe `estimate_cost` ile canlı fiyat göster (debounce'lu).

---

## 3. Job yaşam döngüsü
- Tablo `jobs`: `id`, `tenant_id`, `user_id`, `provider`, `model`, `schema_version`, `input` (kanonik + raw), `status` (bizim enum'umuz), `external_id`, `cost_estimate`, `cost_actual`, `credits_reserved`, `outputs` (bizim storage asset id'leri), `error`, `attempts`, `parent_job_id` (zincirli akışlar için), `created_at`/`updated_at`.
- Akış: oluştur → kredi rezerve et → medya yükle → submit (webhook URL'ine `job_id` + HMAC token) → `processing` → webhook ipucu ya da poller → sonucu API'den doğrula → çıktıları kendi storage'ımıza **aynala** → ffprobe + thumbnail → `completed` → krediyi gerçek maliyetle yakala, farkı iade et. Hata olursa rezervasyonu iade et (sağlayıcı `refunded` bilgisini de işle).
- Poller: üstel backoff (2 sn → 30 sn), modele göre maksimum süre (video 20 dk, avatar 30 dk; config'den), timeout olunca `failed` + iade.
- **Idempotency:** submit için `Idempotency-Key`, webhook işlemesi idempotent, aynı çıktı iki kez aynalanmasın.
- Gerçek zamanlı güncelleme: SSE endpoint'i `/api/jobs/stream` (kullanıcıya ait job event'leri).
- İptal: sağlayıcı destekliyorsa `cancel`, desteklemiyorsa job'u bizde `cancelled` işaretle, sonucu geldiğinde yok say. İade politikası config'den gelsin.

## 4. Depolama
- Tüm girdiler ve çıktılar bizim S3/MinIO'da, içerik hash'iyle (content-addressed) saklansın. Sağlayıcı URL'lerine kalıcı olarak güvenme.
- `assets` tablosu: tür, mime, boyut, süre, çözünürlük, fps, hash, thumbnail, kaynak (`upload`/`job_output`/`edit_render`), sahip.
- Kullanıcıya imzalı, süreli URL ver. Aynalamadan sonra opsiyonel olarak sağlayıcı medyasını `delete_media` ile sil (tenant ayarı).
- Yükleme limitlerini sağlayıcıya göre kontrol et. Gerekirse sağlayıcıya göndermeden önce otomatik sıkıştır veya küçült (ffmpeg/`image` crate).

## 5. Kimlik, kiracılar ve faturalama
- Kullanıcı/organizasyon (tenant), roller (`owner`, `admin`, `member`), e-posta + şifre (argon2), JWT access + refresh; ileride OAuth.
- Kendi platform API key'lerimiz (hash'lenmiş saklanır) olsun, müşteriler panel dışında API ile de kullanabilsin.
- Sağlayıcı key'leri: platform genelinde bizim key'imiz + opsiyonel tenant BYOK. AES-GCM ile şifreli, `secrecy` ile bellekte. Asla loglanmasın.
- **Kredi sistemi:** tenant cüzdanı, `ledger` (her hareket: rezervasyon, yakalama, iade, yükleme, manuel düzeltme). Model veya kategori bazlı **fiyat çarpanı** (sağlayıcı maliyeti × marj). Tenant bazlı aylık limit. Bakiye yetersizse submit edilmesin.
- Ödeme sağlayıcısını şimdilik soyut bırak (`PaymentProvider` trait). İlk implementasyon için iyzico'yu hedefle ama manuel kredi yükleme (admin) ilk fazda yeterli.
- Sağlayıcı bakiyesini (`/account/balance`, `X-Account-Balance`) izle, eşik altına düşünce admin'e uyarı gönder.

---

## 6. AVATAR MODÜLÜ (öncelikli)

### 6.1 Domain
`Avatar { id, tenant_id, name, kind: Photo | Generated | Illustrated, description, style_prompt, reference_assets[], character_sheet: {front, three_quarter, profile, full_body, expressions[]}, default_outfit, default_background, voice: Option<VoiceProfile>, lora: Option<LoraRef>, consent: ConsentRecord, status }`

`VoiceProfile { kind: Tts { provider, model, voice_id } | Cloned { provider, model, voice_id, source_asset }, language, speed, pitch?, sample_asset }`

### 6.2 Avatar oluşturma akışları (sihirbaz UI)
1. **Fotoğraftan:** Kullanıcı 1–10 fotoğraf yükler. Kalite kontrolleri yapılır (yüz algılama, netlik, tek kişi, çözünürlük). Referans tutarlılık modelleriyle (ideogram-character, hf-soul, gemini-omni-character, midjourney omni-reference vb.; capability `ImageReference`) **karakter sayfası** üretilir: ön, 3/4, profil, boy, 4–6 ifade. Kullanıcı beğenmediği kareyi tek tek yeniden üretebilir.
2. **Metinden (sanal avatar / AI influencer):** Tanım (yaş aralığı, stil, kıyafet, ortam) → LLM ile prompt zenginleştirme → 4 aday görsel → seçilen aday → karakter sayfası.
3. **Opsiyonel LoRA eğitimi:** Karakter sayfası + fotoğraflar ile `LoraTraining` capability'si. Eğitim uzun süren bir job; bitince avatar `lora` alanına bağlanır ve görsel üretimlerinde otomatik kullanılır.
4. **Ses:** (a) TTS kütüphanesinden ses seç ve örnek dinle (sağlayıcı ve modeller arası birleşik ses listesi), ya da (b) ses klonla: kullanıcı 30–120 sn kayıt yükler veya tarayıcıda kaydeder. Gürültü ve süre kontrolü yapılır. `VoiceClone` capability'si kullanılır. Onay adımı olan sağlayıcılar (suno-voice-clone `confirm`) için durum makinesi kur.

### 6.3 Avatar kullanım akışları
- **Konuşan avatar videosu:** Script (veya LLM ile script üretimi) → TTS (avatarın sesi) → `TalkingAvatar` modeli (heygen-avatar-6, omnihuman-2-0, kling-v2-avatar...). Modelin ses süresi sınırlarını şemadan veya override'dan oku (ör. heygen 2–60 sn, omnihuman 4–300 sn). **Uzun scriptleri cümle sınırlarından otomatik parçala**, her parçayı ayrı üret ve sahne editörünün birleştirme motoruyla tek videoya dönüştür. Jest/ifade yönlendirmesi için `prompt` alanı.
- **Sahnede avatar:** Avatarın karakter sayfasını referans görsel olarak `ReferenceToVideo` modellerine (kling-o1, seedance omni-reference, veo3.1-reference, grok-1.5-reference...) ver. Ürünle birlikte kullanılabilsin: "avatar ürünü tutuyor" senaryosu için ürün görselleri + avatar referansları birlikte gönderilsin (UGC reklam).
- **Mevcut videoya lipsync:** `Lipsync` capability'si (video + avatarın sesiyle üretilmiş ses).
- **Dublaj/çeviri:** Avatar videosunu başka dile çevir (`Dubbing` / heygen-video-translate / seed-audio video-translation).
- Avatar kütüphanesi ekranı: kart görünümü, avatarla üretilmiş tüm içerikler, kopyala/arşivle.

### 6.4 Rıza ve güvenlik (zorunlu)
- Gerçek bir kişinin fotoğrafı veya sesi kullanılıyorsa, kullanıcıdan "bu kişi benim ya da açık iznim var" beyanı alınsın. `ConsentRecord`'a kim, ne zaman, IP ve beyan metni yazılsın.
- Yüklenen görsel, video ve metinler `Moderation` capability'sinden (muapi `moderate-image/video/text`) geçsin. Sonuç `has_nsfw_contents` ise işaretlensin. Tenant politikasına göre bloklansın.
- Ses klonlama örnekleri ve avatar fotoğrafları için tenant bazlı silme ("avatarı ve tüm verisini sil") özelliği olsun.

---

## 7. Sahne Editörü ve video birleştirme
- **Proje:** sahneler (asset veya job çıktısı, in/out kırpma, reverse, hız 0.5–2x, ses seviyesi/sessiz) + sahneler arası geçişler (`none, fade, fadeblack, fadewhite, dissolve, wipeleft, wiperight, slideleft, slideright, smoothleft, circleopen, circleclose, zoomin, pixelize`; 0.2–1.5 sn) + çıktı ayarları (oran 9:16/1:1/16:9/4:5, sığdırma pad-blur/pad-renk/crop, 720p/1080p, 30fps) + arka plan müziği (fade in/out, ducking) + metin/logo katmanı + otomatik altyazı (`SpeechToText` / ai-captions).
- **ffmpeg pipeline (`media` crate):**
  1. Her sahneyi normalize et: trim → reverse → hız (`setpts`, zincirli `atempo`) → scale + pad/crop → `fps=30` → `format=yuv420p` → `setsar=1`, ses `aresample=48000` stereo. Sesi olmayan klibe `anullsrc` ekle. Bu adım zorunlu; atlanırsa xfade hata verir.
  2. Tüm geçişler `none` ise concat demuxer ile `-c copy`. Değilse `xfade` + `acrossfade` zinciri. `offset` hesabını saf bir fonksiyon olarak yaz ve unit testlerle doğrula.
  3. Müzik: `amix` / `sidechaincompress`, `afade`.
  4. Çıktı: `libx264 -preset veryfast -crf 20 -pix_fmt yuv420p -movflags +faststart`, AAC 192k. İlerleme için `-progress pipe:1`.
  5. Önizleme: 480p `ultrafast`.
- **"Son kareden devam et":** Herhangi bir video asset'inin son karesini çıkar (`-sseof -0.1 -frames:v 1`), yeni üretim formuna başlangıç görseli olarak koy.
- **"İki kare arası üret":** Seçilen iki görseli `ImageToVideo { last_frame: true }` destekleyen bir modele (ör. grok-imagine-video-1-5-image-to-video `last_image`) başlangıç ve bitiş karesi olarak ver.
- **"Uzat":** `VideoExtend` capability'si (ör. grok-imagine-extend).
- Render sonucu `assets` tablosuna `edit_render` olarak düşsün, tekrar sahne olarak kullanılabilsin.

## 8. LLM yardımcıları
- `Llm` capability'si üzerinden: prompt iyileştirici (kullanıcının Türkçe kısa promptunu modele uygun, detaylı İngilizce prompta çevirir; modelin `description`'ını bağlam olarak alır), sahne/script üretici (ürün + hedef kitle → 15/30 sn reklam senaryosu → sahne sahne prompt listesi → tek tıkla sahne editörüne aktarım), altyazı ve sosyal medya metni üretimi.
- Streaming destekleyen modellerde SSE ile token token frontend'e aktar.

## 9. Sonraki fazlar (mimari bunlara hazır olsun, ilk fazda yazma)
- Knowledge / marka bilgi tabanı (RAG; Qdrant + embedding). `crates/knowledge` eklenebilecek şekilde LLM bağlam oluşturma katmanını soyut tut.
- Workflow/DAG motoru (kendi motorumuz; node = capability çağrısı veya ffmpeg adımı).
- Sosyal medya yayınlama (sağlayıcı soyutlamasıyla).
- Storyboard (script → karakterler → shot listesi → toplu üretim).
- 3D, müzik stüdyosu, LoRA ile stil eğitimi.
- White-label: tenant bazlı logo, renk ve alan adı.

---

## 10. Kalite, test ve güvenlik
- **Testler:** `providers/mock` ile tüm akışlar uçtan uca test edilsin. muapi entegrasyon testleri yalnızca **sandbox key** ile ve `#[ignore]` + env flag arkasında çalışsın. HTTP katmanı için `wiremock`. `media` crate'inde offset ve normalize için unit testler, küçük örnek kliplerle golden testler.
- **Sözleşme testi:** muapi `openapi.json` ile örnek modellerin şemalarını karşılaştıran bir test. Kanonik eşlemede kullanılan alanlar şemadan kaybolursa CI kırılsın.
- **Güvenlik:** ffmpeg'e kullanıcı girdisi yalnızca whitelist ve aralık kontrolüyle gitsin. Dosya türü magic bytes ile doğrulansın. SSRF'e karşı kullanıcıdan URL ile medya alırken yalnızca http(s) ve public IP kabul edilsin. Rate limit (tenant ve kullanıcı bazlı). Gizli bilgiler loglarda maskelensin. CORS dar tutulsun.
- **Gözlemlenebilirlik:** `tracing` ile job id'li span'ler, Prometheus metrikleri (job süresi, hata oranı, sağlayıcı bazlı maliyet), yapılandırılmış JSON log.
- **Config:** `config` crate + env. Sağlayıcı ayarları, model override YAML'ları ve fiyat çarpanları dosyadan ve DB'den.

## 11. Fazlar ve kabul kriterleri
**Faz 1: Çekirdek**
- Workspace, DB migration'ları, auth, tenant, assets/storage, Provider trait + muapi + mock, registry senkronizasyonu.
- Kabul: Katalogdaki tüm modeller listeleniyor (kategori, kalite, fiyat filtresiyle). Herhangi bir model için şemadan form üretiliyor, fiyat teklifi görünüyor. Sandbox key ile üretim yapılıyor, sonuç webhook ve poller ile geliyor, çıktı MinIO'ya aynalanıyor, krediler doğru düşüyor ve hata durumunda iade ediliyor.

**Faz 2: Sahne Editörü**
- Kabul: Farklı oranlarda 3 klip (biri sessiz), dissolve + slideleft geçişleriyle render ediliyor. Süre = toplam süre − geçişler (±0.1 sn). Son kareden devam et, iki kare arası üret ve uzat çalışıyor.

**Faz 3: Avatar**
- Kabul: Fotoğraftan avatar → karakter sayfası. Metinden avatar. Ses seçimi ve ses klonlama. 90 saniyelik bir script, model limitine göre otomatik parçalanıp tek konuşan avatar videosu olarak teslim ediliyor. Avatar referanslı sahne üretimi. Rıza kaydı ve moderasyon aktif.

**Faz 4: LLM yardımcıları + ikinci sağlayıcı iskeleti**
- Kabul: Prompt iyileştirici ve reklam senaryosu → sahne editörü akışı çalışıyor. İkinci bir sağlayıcı (ör. fal.ai) için iskelet crate ile, en az bir `ImageToVideo` modeli aynı UI ve akışlarla çalışıyor. Routing'de fallback test edildi.

## 12. Çalışma kuralları
1. Önce eski projeyi ve bu dokümanı oku. Ardından şunları yaz: (a) mimari kararlar (ADR'ler, `docs/adr/`), (b) veri modeli (ER diyagramı, Mermaid), (c) faz bazlı görev listesi. Bunları bana göster, onayımı aldıktan sonra kodlamaya başla.
2. Model listesini, parametreleri veya fiyatları koda gömme. Her şey registry'den gelsin. Koda yalnızca kanonik eşleme override'ları ve UI ipuçları (YAML) girebilir.
3. Her faz sonunda: `cargo fmt`, `cargo clippy -- -D warnings`, testler yeşil, `docker compose up` ile çalışıyor, README güncel.
4. Production muapi key'i ile asla otomatik test çalıştırma. Kredi harcayan her manuel deneme için önce `estimate_cost` sonucunu göster.
5. Belirsiz bir konuda en makul varsayımı yap, ADR'ye yaz ve devam et. Sadece geri dönüşü zor kararlarda dur ve sor.
