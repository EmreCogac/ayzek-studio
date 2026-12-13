# Mimari Karar Kayıtları (ADR)

Durum: **Kabul edildi (ADR-0000).** Revize notu taşıyan ADR'lerde tenant/kredi ifadeleri geçersizdir.

Her ADR şu başlıkları taşır: Bağlam → Karar → Gerekçe/Alternatifler → Sonuçlar → Doğrulanacaklar.
SPEC 12.5 gereği belirsiz noktalarda "en makul varsayım" yapılıp ADR'ye yazıldı; geri dönüşü zor olanlar
[../spec-issues.md](../spec-issues.md) içinde **"Karar gerekiyor"** olarak ayrıca işaretlendi.| # | Başlık |
|---|---|
| [0000](0000-kapsam-ve-kararlar.md) | Kapsam değişikliği ve onaylanan kararlar (K-1…K-9, lisans) |
| [0001](0001-workspace-ve-crate-sinirlari.md) | Workspace, crate sınırları (billing yok, costs var) |
| [0002](0002-provider-soyutlamasi-ve-capability.md) | Provider trait (çekirdek+uzantı), capability, kanonik eşleme |
| [0003](0003-model-registry-ve-sema-versiyonlama.md) | Registry, şema normalizasyonu, versiyonlama |
| [0004](0004-postgres-kuyrugu.md) | Postgres kuyruğu |
| [0005](0005-job-yasam-dongusu.md) | Job durum makinesi, webhook (PUBLIC_BASE_URL), poller, idempotency |
| [0006](0006-depolama.md) | Depolama (content-addressed, kalıcı silme) |
| [0007](0007-maliyet-takibi-costs.md) | **Maliyet takibi (costs): USD kaydı, rapor, bütçe, onay eşiği** |
| [0008](0008-kimlik-yetkilendirme.md) | Kimlik (tek org; ilk kullanıcı owner; davet) |
| [0009](0009-sir-yonetimi.md) | Sağlayıcı key'leri ve sır yönetimi |
| [0010](0010-sema-gudumlu-form.md) | Şema güdümlü form ve doğrulama |
| [0011](0011-frontend.md) | Frontend |
| [0012](0012-medya-pipeline-ffmpeg.md) | ffmpeg pipeline |
| [0013](0013-gercek-zamanli-sse.md) | SSE + LISTEN/NOTIFY |
| [0014](0014-routing-ve-fallback.md) | Routing ve fallback |
| [0015](0015-avatar-orkestrasyon-riza-moderasyon.md) | Avatar, flow, rıza (yapılandırılabilir metin), moderasyon, kalıcı silme |
| [0016](0016-gozlemlenebilirlik-config-test.md) | Gözlemlenebilirlik, config, test |
| [0017](0017-dagitim-ve-repo.md) | Dağıtım, ayrı repo |
| [0018](0018-lisans-spdx-cla-deny.md) | Lisans (PolyForm NC), SPDX, CLA, cargo-deny |
| [0019](0019-sqlx-calisma-zamani-sorgulari.md) | sqlx çalışma zamanı sorguları, test DB |

## Canlı muapi doğrulaması (2026-12-02)

SPEC "uygulamadan önce canlı dokümandan doğrula" dediği için herkese açık uç noktalar (anahtarsız, hiçbir proje verisi gönderilmeden)
okundu. ADR'ler bu bulgulara dayanır; **ham fixture'lar Faz 1'in ilk görevinde repoya alınacak.**

| Bulgu | Sonuç |
|---|---|
| `GET /api/v1/models` **anahtarsız** çalışıyor; 878 model, 870 aktif + 8 `is_coming_soon`; para birimi USD; 863'ünde `estimate_endpoint` var | SPEC ile uyumlu. 15 modelde `estimate_endpoint` yok → statik `cost` fallback (ADR-0007) |
| Kategoriler SPEC'tekinden farklı/eksik: `Lora Support` 17 (SPEC: yok sayıldı), `other` 16, `Audio to Audio` 1, `Video to Audio` 1 | Kategori listesi koda gömülmeyecek, registry'den gelecek |
| `/models` listesinde `input_schema` **yok**; `GET /models/{name}` içinde `input_schema.schemas.input_data` altında | Şema için model başına ayrı istek gerekir (ADR-0003) |
| Şema **standart JSON Schema değil**: `"type": "int"`, `minValue/maxValue/step`, `field: "image"`, `x-order-properties` `input_data` içinde | `jsonschema` crate doğrudan kullanılamaz → normalizasyon katmanı (ADR-0003/0010) |
| Webhook yalnızca **`?webhook=` query** parametresi; OpenAPI'de hiçbir path'in body'sinde `webhook_url` yok (legacy kod body'ye yazıyordu) | Yalnızca query kullanılacak (ADR-0005) |
| Kalite katmanı `/models`'te yok; yalnızca bazı OpenAPI operasyon özetlerinde "`name (balanced)`" biçiminde (≈560/1451 op) | Katman çıkarımı: OpenAPI özeti → ad sezgisi → YAML override (ADR-0003) |
| Endpoint'lerde `team_id` query ve `x-embed-code`, `x-whitelabel-studio` header'ları var | SPEC'te yok; ekip hesabı/white-label ile ilişkili, Faz 1'de kullanılmayacak (spec-issues) |
| Sonuç yolu `GET /api/v1/predictions/{id}/result`; iptal için `/app/cancel_prediction/{request_id}` (`/api/v1` dışında) | `cancel` kararlı API'de değil → `ProviderCapabilities.cancel = Experimental`, varsayılan "bizde iptal" (ADR-0005) |
| `GET /api/v1/account/balance` var | Sağlayıcı bakiye izleme için kullanılacak |
