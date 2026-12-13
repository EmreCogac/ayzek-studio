# ADR-0016: Gözlemlenebilirlik, konfigürasyon ve test stratejisi

- Durum: Önerildi · Tarih: 2026-12-02
- **Revize (ADR-0000):** `tenant_id`, kredi/cüzdan/ledger ve BYOK kavramları kaldırıldı (tek organizasyon, USD maliyet kaydı — ADR-0007). Metindeki ilgili ifadeleri bu notla okuyun.

## Karar

### Gözlemlenebilirlik
- `tracing` + `tracing-subscriber` **JSON** log; her HTTP isteği `request_id`, her job `job_id`/`tenant_id`/`provider`/`model` span alanlarıyla; worker görevleri `task_id`+`kind`.
- Sır maskeleme: `secrecy` tipleri + log alan listesi testi (ADR-0009); URL'lerde `?token=`, `ticket=`, `webhook=` sorgu parametreleri log katmanında maskelenir.
- Prometheus: `metrics` + `metrics-exporter-prometheus`, `/metrics` **yalnızca iç ağda/ayrı porttan**. Metrikler: `jobs_total{status,provider,capability}`, `job_duration_seconds` (histogram), `provider_request_seconds`, `provider_cost_usd_total{provider,model_family}`, `credits_captured_total`, `queue_depth{kind}`, `task_attempts`, `sse_clients`, `render_seconds`, `registry_sync_seconds`, `ledger_invariant_violations` (0 olmalı).
- Sağlık: `/healthz` (süreç), `/readyz` (DB + S3 + migration sürümü).

### Konfigürasyon
- `config` crate: `config/default.toml` → ortam dosyası → **env** (`APP__SECTION__KEY`), doğrulama başlangıçta (eksik/geçersizse çıkış, **sır değerleri yazdırılmadan**).
- Dosya tabanlı veri: `config/model-overrides/*.yml` (kanonik eşleme, capability_traits, kalite katmanı), `config/ui-overrides/*.yml` (form ipuçları), `config/pricing.yml` (**yalnızca başlangıç tohumu**; çalışma zamanında DB `price_rules` gerçektir). YAML ayrıştırıcı: `serde_yaml` arşivlendi → **`serde_norway`** (bakımlı fork; Faz 1 başında sürüm/uygunluk doğrulanır).
- Sağlayıcı ve tenant ayarları DB'de; admin panelden değişir.

### Test piramidi
| Katman | Araç | Kural |
|---|---|---|
| Birim (saf) | `cargo test` | offset, script parçalama, fiyat çözümleme, durum geçişleri, kanonik eşleme |
| Property | `proptest` | ledger invariant (Σ ledger = bakiye, rezerve ≥ 0), xfade süre formülü |
| Repository | `sqlx` + gerçek Postgres (`testcontainers` veya compose servisi), her test kendi şeması | tenant izolasyon tablosu |
| Sağlayıcı HTTP | **`wiremock`** | muapi istemcisi: auth, hata/yeniden deneme, şema normalizasyonu (canlıdan alınan **fixture**'larla) |
| Uçtan uca | `providers/mock` | tüm akış: submit→webhook→poll→mirror→ledger; hata/çökme/çift webhook/iptal/timeout enjeksiyonu |
| Sözleşme | canlı **herkese açık** `GET /models`, `/openapi.json` (anahtarsız) | kanonik eşlemede kullanılan alan canlı şemadan kaybolursa CI kırılır; `type` değer envanteri değişirse uyarı. Ağ erişimi olmayan CI için fixture modu |
| Canlı sandbox | `#[ignore]` + `LIVE_SANDBOX=1` + **sandbox key doğrulaması** | production key varken çalışmaz (ADR-0009). Her harcama potansiyelli deneme öncesi `estimate_cost` çıktısı basılır (SPEC 12.4) |
| media golden | ffmpeg `lavfi` ile üretilen klipler | ADR-0012 |
| Frontend | Vitest + Playwright (mock provider) | şema-form tablo testleri |

- **Kabul testleri fazlarla birebir** (`tests/acceptance/phase{1..4}.rs`): her kabul maddesi bir test adıyla izlenebilir (docs/plan.md matrisi).
- **CI (GitHub Actions):** `fmt --check`, `clippy -D warnings`, `cargo deny`, `sqlx prepare --check`, test (Postgres+MinIO servisleri), web `lint+typecheck+test+build`, OpenAPI client drift kontrolü, Docker imajı build (push yalnızca `main`/tag). Legacy'nin `docker-publish.yml`'i bu akışa evrilir.

## Alternatifler
- Canlı muapi'ye karşı CI: SPEC yasak (production), sandbox bile yavaş/flaky → yalnızca elle/gece.

## Sonuçlar
+ SPEC 12.3 "fmt, clippy, testler yeşil, compose çalışıyor" her faz çıkışı için otomatik kapı olur.
