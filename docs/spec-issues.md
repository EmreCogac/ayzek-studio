# SPEC'te Belirsiz, Eksik veya Çelişkili Noktalar
n> **Güncelleme (ADR-0000):** K-1…K-9 kararları verildi. K-1: ayrı repo; K-2: veri taşınmaz; K-3: ilk kullanıcı owner, davetle; K-4/K-5: geçersiz (kredi yok); K-6: rıza+kalıcı silme, metinler yapılandırılabilir; K-7: `PUBLIC_BASE_URL`, boşsa yalnız poller; K-8: dokunulmadı; K-9: fal.ai Faz 4. Aşağıdaki kredi/tenant içeren maddeler geçersizdir.

SPEC: [spec.md](spec.md) (kullanıcı mesajında `SPEC.md` olarak anıldı; **dosya adı küçük harfli `spec.md`** — Windows'ta fark etmez, Linux/CI'da etkiler → tek ad seçilmeli, bkz. S-A1).
Her madde: **ne**, **neden sorun**, **şimdilik yaptığım varsayım** (SPEC 12.5: makul varsayım → ADR'ye yaz → devam) ve ilgili ADR.
**Bölüm K** geri dönüşü zor olduğu için SPEC 12.5 uyarınca **durup soruyorum**; diğerleri varsayımla ilerler, itirazın yoksa onaylanmış sayılır.

Etiketler: `canlı` = 2026-12-02'de muapi'nin herkese açık uçlarıyla doğrulanan bulgu (bkz. [adr/README.md](adr/README.md)).

---

## K — Karar gerekiyor (geri dönüşü zor)

| ID | Soru | Neden zor geri dönülür | Önerim (varsayılan) |
|---|---|---|---|
| **K-1** | **Legacy kod nereye?** SPEC "eski proje `legacy/` klasöründe" diyor; **böyle klasör yok**, legacy repo kökünde ve çalışan sunucu dağıtımı (`docker-compose.server.yml`, GHCR imajı) buna bağlı. | Taşıma, CI/Docker yollarını ve çalışan dağıtımın yeniden üretilebilirliğini değiştirir. | Tek bir `git mv` commit'i ile `legacy/`'ye taşı (geçmiş korunur), legacy imajını etiketle, yeni kökü Rust workspace yap (ADR-0017). |
| **K-2** | **Legacy veri taşınsın mı?** (kullanıcı, kredi bakiyesi, geçmiş üretimler, özel API anahtarı) | Taşınmazsa geri alınamaz; taşınırsa şema/eşleme iş yükü. Üretim URL'leri ≈1 saatte öldüğü için geçmiş videolar zaten kurtarılamaz (`backup/ugc-yedek.sql` sadece metaveri verir). | **Taşıma yok.** İsteğe bağlı `legacy-import`: kullanıcı + açılış bakiyesi (`ledger.topup`) + prompt/ayar arşivi (medya yok). |
| **K-3** | **Kayıt ve yönetici modeli:** açık kayıt var mı, yoksa davet/admin mi? SPEC'te hem "tenant `owner/admin/member`" hem de "admin panel (registry sync, model gizle, manuel kredi)" var ama **platform yöneticisi** rolü tanımsız. Parola sıfırlama için e-posta altyapısı da yok. | Rol modeli ve kimlik şeması (users/memberships) sonradan değiştirmesi zor; açık kayıt kötüye kullanım ve maliyet riski. | Kapalı kayıt (legacy davranışı), `users.is_platform_admin` ayrı bayrak, davetle üye ekleme, parola sıfırlama admin eliyle; SMTP sonra (ADR-0008). |
| **K-4** | **Kredi birimi, para birimi, KDV.** SPEC "kredi" diyor ama 1 kredi neye eşit? Satış TRY mi USD mi? Fatura/KDV? Legacy kredisi muapi'nin dahili kredisine benzer tam sayılardı (Veo 500–740/sn). | Ledger birimi ve fiyat sayfaları müşteriye taahhüt edilince değişmesi çok acı. | Soyut kredi, **1 kredi = 0,01 USD liste maliyeti**, mili-kredi `BIGINT`, çarpanla satış; para birimi/KDV ödeme fazına (ADR-0007). |
| **K-5** | **BYOK iken ücretlendirme.** Legacy: özel anahtar → kredi 0 / "∞". SPEC: "platform key + opsiyonel tenant BYOK" ama BYOK'ta kredi düşer mi? | Fiyat modeli ve müşteri beklentisi. | BYOK'ta sağlayıcı maliyeti tenant'ın; platform ücreti `byok_fee_multiplier` (varsayılan **0** = legacy). |
| **K-6** | **Biyometrik veri (yüz/ses) ve KVKK/GDPR.** SPEC yalnızca "rıza kaydı" ve silme istiyor. Yüz/ses **özel nitelikli kişisel veri**; aydınlatma metni, açık rıza metni, saklama süresi, sağlayıcıya aktarım (yurt dışı) için hukuki görüş gerekir. Ayrıca her yüklemenin moderasyon çağrısı **maliyet** yaratır: kim öder? | Hukuki yükümlülük + rıza metni sürümleri; yanlış tasarım sonradan düzeltilemez (kayıtlı rıza). | Rıza kaydı sürümlü/tam metinli (ADR-0015); metni sen/hukuk onaylar; moderasyon maliyeti platforma; hukuki gözden geçirme Faz 3 öncesi **blokaj**. |
| **K-7** | **Ters proxy / TLS / dış erişim.** Ubuntu ev sunucusu: Caddy/nginx compose'a girsin mi? Webhook için herkese açık HTTPS adresi var mı (tünel, domain)? | Domain/TLS kararı ve webhook URL'leri kalıcı. | Compose'a proxy **koymuyorum**; API `127.0.0.1`; `PUBLIC_BASE_URL` yoksa **yalnızca poller** (sistem webhook'suz çalışır, ADR-0005). |
| **K-8** | **Mevcut gizli anahtarlar.** `.env` (gerçek `UGC_API_KEY`, `WEBHOOK_SECRET`, admin parola), `backup/ugc-yedek.sql`, `deploy/` diskte (git'te değil). Yeni sistemde yeniden kullanılmamalı. | Sızmış anahtarın yeniden kullanımı. | Faz 1'de **yeni** key/secret üret; eskileri muapi panelinden iptal et. Bu dosyaları ben **okumadım/içermiyorum**. |
| **K-9** | **İkinci sağlayıcı hangisi?** SPEC "ör. fal.ai". Kabul kriteri "en az bir `ImageToVideo` modeli aynı UI'la çalışıyor" gerçek hesap/kredi gerektirir; kural 12.4 yalnızca **muapi production**'ı yasaklıyor. | Sağlayıcı adaptörünün biçimi (queue API, şema) buna bağlı. | fal.ai; kabul testi `wiremock` ile, gerçek çağrı yalnızca senin test key'inle elle. |

---

## S-A — Çelişkiler ve SPEC ↔ gerçeklik uyuşmazlıkları

| ID | Bulgu | Etki | Varsayım / çözüm |
|---|---|---|---|
| S-A1 | `legacy/` yok (K-1); `SPEC.md` vs `spec.md` adı; kullanıcı mesajındaki yol büyük harfli. | Linux'ta dosya bulunamaz; yönergeler yanıltır. | Kanonik ad **`docs/spec.md`**; bağlantılar küçük harf. |
| S-A2 | **`webhook_url` gövde alanı** — SPEC 1.3 "bazı şemalarda body'de var" diyor; **canlı OpenAPI'de 1386 path'te hiçbir body'de yok** (`canlı`). Legacy de bunu gövdeye yazıyordu → webhook büyük olasılıkla **hiç tetiklenmiyor**, durum yoklamayla (sunucu liste isteğinde) güncelleniyordu. | Webhook güvenilirliği; ADR-0005'in temeli. | Yalnızca `?webhook=` query; poller her zaman açık. |
| S-A3 | **Kalite katmanı** SPEC 1.5'te "OpenAPI özetinde" deniyor; `/models`'te yok; özet etiketi yalnızca bir kısım op'ta ("`ad (balanced)`", ≈560/1451) ve bazı model özetleri (ör. `grok-imagine-image-to-video`) etiketsiz (`canlı`). | "Kalite filtresi" kabul kriteri eksik veriyle karşılanamaz. | Çıkarım sırası: özet → ad sezgisi → YAML; belirsiz → `unknown` (ADR-0003). |
| S-A4 | **Şema "JSON Schema" varsayımı yanlış:** `"type":"int"`, `minValue/maxValue/step`, şema `input_schema.schemas.input_data` içinde, `x-order-properties` orada (`canlı`). SPEC "`jsonschema` ile doğrula" diyor. | `jsonschema` crate'i ham şemayı reddeder. | Normalizasyon katmanı + lenient doğrulama (ADR-0003/0010). |
| S-A5 | **Faz sırası:** avatar (Faz 3) "LLM ile prompt zenginleştirme", "LLM ile script üretimi" ister; LLM yardımcıları Faz 4'te. | Faz 3 kabulü Faz 4'e bağımlı. | `crates/assist` **çekirdeği** (tek `Llm` çağrısı) Faz 3'e çekildi; yardımcılar/streaming/UI Faz 4 (plan §3.1). |
| S-A6 | **Moderasyon:** SPEC 6.4 "yüklenen tüm görsel/video/metin" moderasyondan geçsin; Faz kabulünde moderasyon yalnızca Faz 3. Faz 1–2 yüklemeleri korumasız. | Güvenlik açığı penceresi. | Faz 1'de `ModerationGate` kancası + `moderation_status` sütunu (varsayılan `skipped`); Faz 3'te etkinleşir; ayrıca Faz 1'de tenant ayarı `off`. |
| S-A7 | **Content-addressed (global hash) ↔ tenant bazlı silme/gizlilik.** Global dedupe, başka tenant'ın aynı dosyasına referans bırakır. | Silme garantisi ihlali. | Anahtar tenant önekli (`t/{tenant}/…`), dedupe tenant içinde (ADR-0006). |
| S-A8 | **Faz 2 kabulü ↔ Bölüm 7 kapsamı:** Bölüm 7 müzik/ducking/metin/logo/**otomatik altyazı** (`SpeechToText`) sayıyor; Faz 2 kabulü yalnızca 3 klip + geçişler + 3 akış. | Faz 2'nin sınırı belirsiz. | Faz 2 = klipler+geçişler+müzik temel+3 akış; **2b** = metin/logo/ducking/altyazı (STT model gerektirir). |
| S-A9 | **`ffprobe`/thumbnail** SPEC'te `storage`'ta ama bunlar ffmpeg işi; `storage` → `media` bağımlılığı gerekir; `media` Faz 2'de başlıyor görünüyor. | Faz 1'de `media` yok → thumbnail/probe nereye? | Probe/thumbnail/frame `media`'da, Faz 1'de başlar (ADR-0001 sapması). |
| S-A10 | **Kategori sayıları:** SPEC listesi `Lora Support (17)`, `other (16)`, `Audio to Audio (1)`, `Video to Audio (1)` içermiyor/eksik sayıyor (`canlı`: toplam 878, 8 `coming_soon`, 15'inde `estimate_endpoint` yok). "Katalogdaki **tüm** modeller listeleniyor" kabulü coming-soon/devre dışıları kapsıyor mu? | Kabul testi belirsiz. | Tüm 878 listelenir (varsayılan görünümde gizli/coming-soon hariç, filtreyle açılır); kategoriler dinamik. |
| S-A11 | **İptal:** SPEC `cancel` uç noktasını trait'e koyuyor; kararlı `/api/v1` altında yok, `/app/cancel_prediction/{id}` var (`canlı`; "app" ön eki iç/arayüz API'si olabilir). | Kararsız API'ye bağımlılık. | Varsayılan "bizde iptal" + `Experimental` bayrağı (ADR-0005). |
| S-A12 | `Avatar.consent: ConsentRecord` **tek**; fakat fotoğraf ve ses **farklı kişilere** ait olabilir, kopyalama/aktarım da var. | Rıza kapsamı eksik. | Çoklu `consent_records` (konu: avatar/ses/asset) (ADR-0015). |
| S-A13 | **LoRA sağlayıcı bağımlıdır** (muapi'de eğitilen ağırlık yalnızca muapi `*-lora` uçlarında geçerli), SPEC "sağlayıcı-bağımsız" + "fallback" ister. | Fallback LoRA'lı isteği bozar. | `avatar_loras` sağlayıcı+taban modele bağlı; o istek fallback'e gitmez (ADR-0014). |
| S-A14 | **"Kod taşınmayacak, davranış taşınacak"** ↔ SPEC 12.1 "legacy/" ↔ çalışan prod. | Davranış tanımı yazılı değildi. | `docs/legacy-ux.md` davranış sözleşmesi olarak kullanılır. |

---

## S-B — Belirsizlikler (varsayımla ilerliyorum)

| ID | Belirsizlik | Varsayım | ADR |
|---|---|---|---|
| S-B1 | `jobs.status` "bizim enum'umuz" tanımsız. | `queued→preparing→submitting→submitted→running→mirroring→completed|failed|cancelled`. | 0005 |
| S-B2 | Tahmin ≠ gerçek maliyet: gerçek rezervasyonu **aşarsa** ne olacak? Dinamik fiyatlı modeller. | Tampon %10, aşım `overdraft_limit` içinde `adjustment`. | 0007 |
| S-B3 | Webhook'un çalışması için **herkese açık URL** gerekir; ev sunucusunda var mı? | Opsiyonel; yoksa yalnız poller. | 0005 |
| S-B4 | **Hayalet job:** muapi idempotency anahtarı sunmuyor; submit sonrası/DB öncesi çökme çift ücret yaratabilir. | Write-ahead `submitting` + `reconcile` (`/history`) + güvenli iade. `/history` biçimi doğrulanmadı. | 0005 |
| S-B5 | Sağlayıcıya **yüklediğimiz girdi** dosyalarını silme yolu SPEC'te yok (yalnızca çıktı için `delete_media`). | Belgelenir; sağlayıcı süresi dolunca kendiliğinden düşer. | 0006 |
| S-B6 | 878 modelin **kanonik↔sağlayıcı alan eşlemesi** elle yazılamaz; "her model için eşleme tutulur" ifadesi ölçeklenmez. | Kural tabanlı (ad sözlüğü + `field` ipucu) + aile YAML'ı. | 0002 |
| S-B7 | **`estimate-cost`** ücretsiz mi, hız limiti var mı? Form başına debounce'lu çağrı. | Cache + debounce; sandbox'ta ölçülecek. | 0007 |
| S-B8 | SSE kimlik doğrulaması (`EventSource` header gönderemez); JWT'nin tarayıcıda nerede durduğu. | Kısa ömürlü bilet + HttpOnly refresh cookie. | 0008, 0013 |
| S-B9 | Rate limit çoklu instance'ta ortak sayaç gerektirir; Redis yok. | Tek sunucu, bellek içi (`tower-governor`). | 0008 |
| S-B10 | Avatar `kind: Illustrated` için oluşturma akışı **tanımsız** (6.2 yalnızca fotoğraf ve metin). | Metinden akışın stil bayrağı; ayrı akış yok. | 0015 |
| S-B11 | Avatar `status` yaşam döngüsü tanımsız. | `draft|generating|awaiting_user|ready|archived|deleting`. | 0015 |
| S-B12 | "1–10 fotoğraf" ↔ `ImageReference` modellerinin kabul ettiği referans sayısı **modele göre değişir** (ör. tek referans). | `max_reference_images` trait'i; model seçimi buna göre. | 0002, 0015 |
| S-B13 | Konuşan video: model sınırı ses **süresi**; süre ancak TTS'ten sonra bilinir; heygen/omnihuman sınırları şemada olmayabilir. | Tahmin→TTS→ffprobe→yeniden böl; sınırlar YAML'da. | 0015 |
| S-B14 | Birleşik **TTS ses listesi** için `Provider` trait'inde yöntem yok; klonlama onayı (`confirm`) ve `suno-voices` CRUD da. | `VoiceOps` uzantısı. | 0002 |
| S-B15 | Moderasyon sağlayıcısı erişilemezse **fail-open/closed**; her çağrının maliyeti. | Avatar/ses için `closed`, diğer `open`; maliyet platformda (K-6). | 0015 |
| S-B16 | "Tenant bazlı aylık limit": kredi mi, USD mi, harcama mı (rezerve dahil mi)? | Yakalanan kredi toplamı (rezerve hariç). | 0007 |
| S-B17 | LLM/metin job'ları: sakla mı, saklama süresi, gizlilik? | `jobs.result` içinde, tenant `retention_days`. | 0005 |
| S-B18 | Arayüz dili: yalnız TR mi, çoklu dil mi? Prompt iyileştirici Türkçe→İngilizce varsayıyor. | i18n altyapısı, `tr` varsayılan, `en` sonra. | 0011 |
| S-B19 | CI/CD ve imaj kayıt defteri SPEC'te yok; legacy GHCR kullanıyordu. | GitHub Actions + GHCR sürdürülür. | 0016, 0017 |
| S-B20 | Silme semantiği: legacy hard-delete; SPEC "geçmiş bozulmasın". | Kullanıcı kaydı soft-delete; ledger/olaylar/rıza asla silinmez. | data-model |
| S-B21 | Muapi `team_id` query parametresi, `x-embed-code`, `x-whitelabel-studio` header'ları (`canlı`) SPEC'te geçmiyor; ekip/white-label bakiyesi. | Faz 1'de kullanılmaz; provider config alanı olarak ayrılır. | 0002 |
| S-B22 | `cost` alanının sayısal biçimi, `amount_credits` ↔ `amount_usd` hangisi gerçek, `bonus_credits_used`. | USD gerçek kaynak; sandbox ile doğrulanır. | 0007 |
| S-B23 | Yönetici paneli kapsamı ("admin panel") yalnızca sayılmış (sync, gizle/göster, çarpan, varsayılan, manuel kredi). Kullanıcı/tenant yönetimi, denetim günlüğü, sağlık? | Bunların hepsi Faz 1'de minimal. | plan §1.12 |

---

## S-C — Teknik eksikler ve araç riskleri

| ID | Bulgu | Çözüm |
|---|---|---|
| S-C1 | `Provider` trait'inde eksikler: `account_balance`, `list_voices`, `confirm`, LLM stream, model şeması için ayrı çağrı (`sync_catalog` 878 şemayı tek çağrıda döndüremez). `Money`, `MediaSource`, `SubmitRequest`, `JobSnapshot` tanımsız. | Trait'i çekirdek+uzantı olarak böldüm (ADR-0002). |
| S-C2 | **Yüz algılama/netlik** için Rust yerel çözümü SPEC'te yok (capability listesinde yok). | Faz 3 başında spike: `ort`+ONNX yüz dedektörü vs `Llm` görsel anlama (ADR-0015 §15.6). |
| S-C3 | `serde_yaml` **arşivlendi/deprecated**; SPEC YAML override ister. | `serde_norway` (bakımlı fork), Faz 1'de sürüm doğrulanır (ADR-0016). |
| S-C4 | `apalis` ↔ `sqlx` sürüm bağı ve ledger ile aynı transaction'da kuyruk yazımı. | Kendi minimal kuyruk (ADR-0004). |
| S-C5 | `utoipa` + OpenAPI→TS client: üretim dosyası drift riski. | CI drift kontrolü (ADR-0011). |
| S-C6 | ffmpeg sürümüne bağlı `xfade` davranışı; Alpine/musl uyumsuzluğu. | Debian slim + pinli ffmpeg (ADR-0012/0017). |
| S-C7 | `object_store` imzalı URL desteği S3/MinIO için `Signer` ile; Windows geliştirme ortamında MinIO yok. | `LocalFileSystem` backend'i testlerde (ADR-0006). |
| S-C8 | Postgres `NOTIFY` 8 KB, garantisiz; SSE olay kaybı. | Tablo gerçek kaynak, `Last-Event-ID` ile yeniden oynatma (ADR-0013). |
| S-C9 | Windows geliştirme + Linux hedef: yol/satır sonu/`sqlx` offline; `cargo` Docker içinde mi yerelde mi çalışacak? | Geliştirme Docker Compose + `cargo` yerel; `.gitattributes` ile LF. |
| S-C10 | Test verisi: örnek klipler repoda binary olmasın. | `lavfi` ile testte üretim (ADR-0012). |

---

## S-D — Ürün, etik ve hukuk

| ID | Konu | Not |
|---|---|---|
| S-D1 | **Rıza yalnızca beyan.** Gerçek bir kişinin (ünlü/üçüncü kişi) yüzü/sesiyle kötüye kullanım teknik olarak engellenmiyor. | Rıza + moderasyon + (öneri) yüz eşleşme/ünlü tanıma moderasyonu sağlayıcıda varsa; aksi halde risk kabulü. |
| S-D2 | **Sentetik içerik etiketi/filigran:** AB AI Act / platform politikaları AI üretimi içerik işaretlemeyi gerektirebilir. SPEC'te yok. | Çıktı meta verisine `ai_generated` alanı + opsiyonel görünür etiket tenant ayarı (öneri). |
| S-D3 | **Sağlayıcı kullanım şartları:** gerçek kişi avatarı/ses klonlama (ör. suno-voice-clone onay adımı) sağlayıcı politikalarına tabi. | Onay adımı durum makinesine işlenir; politikalar Faz 3 öncesi okunur. |
| S-D4 | **Parçalı avatar videosunda süreklilik** (poz/ışık/ses tonu kesim noktalarında sıçrar) için teknik garanti yok. | Aynı referans+seed, kısa çapraz geçiş seçeneği, kullanıcıya şeffaf uyarı; "parçayı yeniden üret". |
| S-D5 | Legacy Grok **"spicy"** modu ve içerik politikası/moderasyon ilkeleriyle ilişkisi. | Tenant içerik politikası + model bazlı gizleme; varsayılan gizli. |
| S-D6 | README'deki **`@image1`, `@image2` prompt atıfı** koda uygulanmamış; bazı modeller (seedance omni-reference) bu sözdizimini bekleyebilir. | Şema açıklamasına göre; Faz 4 prompt iyileştirici referans sırasını bilir. |
| S-D7 | Legacy README'de Stripe/Google girişi/fiyat sayfası vaadi vs kodun gerçeği (tek yönetici). | Yeni README yalnızca gerçekleşenleri anlatır. |

---

## Onay beklerken cevabını istediklerim (öncelik sırasıyla)
1. **K-1** legacy'yi `legacy/`'ye taşıyayım mı? (önerim: evet, tek commit)
2. **K-3** kayıt modeli: kapalı kayıt + platform admin bayrağı + davet (önerim: evet)
3. **K-4** kredi birimi ve para birimi (önerim: 1 kredi = 0,01 USD liste maliyeti, para birimi sonra)
4. **K-5** BYOK'ta kredi düşmesin mi? (önerim: düşmesin, legacy gibi)
5. **K-2** legacy verisi taşınmasın (önerim) — onay?
6. **K-9** ikinci sağlayıcı fal.ai mi?
7. **K-6/K-7/K-8**: hukuki gözden geçirme sürecin, ters proxy kararın ve eski anahtarların iptali sende; yalnızca takip için işaretli.
