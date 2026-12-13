# ADR-0015: Avatar domain'i, flow (orkestrasyon) job'ları, rıza ve moderasyon

- Durum: Önerildi · Tarih: 2026-12-02
- **Revize (ADR-0000):** `tenant_id`, kredi/cüzdan/ledger ve BYOK kavramları kaldırıldı (tek organizasyon, USD maliyet kaydı — ADR-0007). Metindeki ilgili ifadeleri bu notla okuyun.

## Bağlam
SPEC 6: tutarlı karakter, ses, konuşan avatar, rıza + moderasyon. SPEC'te `jobs.parent_job_id` var ama çok adımlı akışların (karakter sayfası = ~8 üretim; 90 sn konuşan video = TTS×N → avatar×N → birleştir) nasıl yürütüleceği tanımlı değil.
Ayrıca yüz/ses **biyometrik kişisel veridir** (KVKK/GDPR özel kategori) — SPEC yalnızca "rıza kaydı" diyor.

## Karar

### 15.1 Flow job'ları
- `jobs.kind`: `generation` (sağlayıcı çağrısı) | `render` (yerel ffmpeg) | `flow` (orkestratör; sağlayıcı çağrısı yok) | `local` (probe, kalite kontrol).
- Flow = **durum makinesi**; durum `jobs.flow_state jsonb`'da; çocuk job tamamlanınca/başarısız olunca ebeveyne `flow_step` görevi düşer, ebeveyn bir sonraki adımı (paralel çocuk kümesi dahil) üretir. Adımlar **idempotent** (aynı adım iki kez çalışırsa aynı çocuğu üretir; `child_key` UNIQUE).
- Tanımlı flow'lar (`crates/avatar/flows/`): `character_sheet`, `candidates_from_text`, `lora_training`, `voice_clone` (onay adımı dahil), `talking_video`, `scene_with_avatar`, `lipsync_existing`, `dub_video`. Her biri `Flow` trait'i: `start(input) -> FlowState`, `on_child(state, child) -> Next`.
- Faturalama: ebeveyne tek rezervasyon (ADR-0007). Kısmi başarısızlıkta: tamamlanan çocuklar korunur (kullanıcı "başarısız parçayı yeniden dene" der), kalan rezervasyon açıkça kullanıcıya iade edilmeden flow `failed` olmaz — `awaiting_user` durumu eklenir (SPEC'te "beğenmediği kareyi yeniden üretir" ile uyumlu).

### 15.2 Konuşan avatar videosu — script parçalama
Model sınırları ses **süresi** (heygen 2–60 sn, omnihuman 4–300 sn; şemada olmayabilir → YAML `capability_traits.audio_seconds`). Algoritma:
1. Script → cümle sınırlarıyla böl (Türkçe kısaltma/ondalık hatalarına dayanıklı kural + `Llm` capability'siyle "doğal duraklar" isteğe bağlı).
2. Her cümleyi TTS'e **önce** gönder (süre ancak sesten bilinir) veya karakter-başına süre tahminiyle gruplayıp sonra gerçek süreyi `ffprobe` ile doğrula; sınır aşılırsa grubu yeniden böl (en fazla 2 tur).
3. Her grup: TTS(ses, avatarın `VoiceProfile`'ı) → `TalkingAvatar` modeli (aynı portre/karakter referansı, `prompt` ile ifade) → çıktı.
4. Parçalar `media` birleştirme motoruyla tek videoya (kesim noktalarında 0.15–0.3 sn çapraz geçiş seçeneği). Parçalar arası kimlik/poz sürekliliği için **aynı referans görsel + sabit seed** kullanılır; garanti verilmez (S-D notu).
Birim testler saf fonksiyonlarla (cümle bölme, gruplama) yazılır.

### 15.3 Rıza (`consent_records`)
- **Kayıt başına konu:** `subject_kind (avatar|voice|asset)`; avatar fotoğrafı ve **ses** ayrı kişiye ait olabileceği için SPEC'teki tek `Avatar.consent` yerine **çoklu rıza**. Alanlar: kim (user), ne zaman, IP (`X-Forwarded-For` yalnızca güvenilir proxy listesinden), user-agent, `statement_version` + **tam beyan metni**, `subject_is_self`, (değilse) kişi adı + yazılı izin dosyası asset'i.
- **Zorunluluk:** gerçek kişi görseli/sesi içeren avatar/ses profili rıza kaydı olmadan `ready` olamaz; üretim uç noktaları rızası eksik avatarı reddeder. Rıza **geri alınabilir** (`revoked_at`) → avatar `archived`, yeni üretim engellenir; mevcut içerik politikası tenant ayarında.
- Rıza kayıtları avatar silinse bile **hukuki saklama süresi** boyunca tutulur (anonimleştirilmiş referansla); silme akışı bunu bilir.
- Kopyalama: avatar yalnızca **aynı tenant** içinde kopyalanır; rıza kaydı kopyalanmaz, kopya aynı rızaya referans verir.

### 15.4 Moderasyon
- Hook noktası Faz 1'de: `assets.moderation_status (pending|clean|flagged|blocked|skipped)` ve yükleme/aynalama hattında `ModerationGate` trait'i (varsayılan: `skipped`). **Faz 3'te** muapi `moderate-image/video/text` ile etkinleşir; `has_nsfw_contents` ve model sonucu `moderation_results`'a yazılır.
- Tenant politikası `tenants.settings.moderation = { mode: off|flag|block, categories, fail: open|closed }`. Moderasyon sağlayıcısı erişilemezse varsayılan `fail=closed` (avatar/ses yüklemelerinde), diğerlerinde `open`. Her moderasyon çağrısı kredi/maliyet yaratır → ledger'a `upload_fee` ya da platform maliyeti (K-6).
- Metin prompt'ları da moderasyon kapsamında (`moderate-text`), ancak gecikme için **asenkron + submit öncesi kapı** (yalnızca `block` modunda senkron).

### 15.5 Silme ("avatarı ve tüm verisini sil")
Sıra: avatar → `deleting`; sağlayıcıdaki klon sesler (`VoiceOps::delete_voice`), LoRA ağırlıkları (varsa), avatar'a bağlı asset'ler soft-delete → `purge_media`; üretilmiş videolar **ayrı soru** (kullanıcıya "avatarla üretilmiş N içerik de silinsin mi?"); `consent_records` anonimleşir; ledger dokunulmaz; `audit_log` yazılır.

### 15.6 Kalite kontrolleri
Yüz algılama/netlik/tek kişi/çözünürlük: **varsayım** — Faz 3'te `ort` (ONNX Runtime) + küçük açık lisanslı yüz dedektörü (yerel, ağ gerektirmez); alternatif: `Llm` görsel anlama. Ses: ffmpeg `silencedetect`/`astats` ile süre, gürültü tabanı, kırpma. Seçim Faz 3 başında spike ile netleşir (S-C).

## Alternatifler
- Her flow'u worker içinde tek uzun görev olarak yazmak: çökmeye dayanıksız, kısmi sonuç kaybolur. Reddedildi.
- Harici workflow motoru (Temporal): ek altyapı. Reddedildi (SPEC Faz 9'da kendi DAG motorumuz).

## Sonuçlar
+ Flow'lar yeniden başlatılabilir, kısmi sonuç korunur, SSE ile adım adım izlenir.
− `flow_state` şeması sürümlenmeli (`flow_version`) — flow kodu değişince çalışan eski flow'lar bozulmasın.
