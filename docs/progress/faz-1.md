# Faz 1 — Çekirdek (branch `faz-1`)

## Yapılanlar
- **Workspace** (`core, media, storage, registry, costs, jobs, api, app, providers/{mock,muapi}`), tek migration (`0001_core.sql`), SPDX başlıkları, PolyForm-NC lisansı, CLA, `deny.toml`, CI iş akışı.
- **core:** Provider trait'i (çekirdek + `VoiceOps`/`LlmOps` uzantıları, `is_configured`), `Usd` (µ$), capability taksonomisi, kanonik alanlar, job durum makinesi, AES-GCM zarf şifreleme, HMAC webhook token'ı, `testkit` (test başına geçici DB) — [ADR-0001](../adr/0001-workspace-ve-crate-sinirlari.md), [0002](../adr/0002-provider-soyutlamasi-ve-capability.md), [0019](../adr/0019-sqlx-calisma-zamani-sorgulari.md).
- **media (temel):** ffprobe, thumbnail, son kare, görsel küçültme, güvenli süreç çalıştırıcı, `lavfi` ile test medyası — [ADR-0012](../adr/0012-medya-pipeline-ffmpeg.md).
- **storage:** content-addressed blob (`object_store`), magic-bytes, **SSRF korumalı** indirme (DNS pin + yönlendirme yeniden doğrulama), ingest/aynalama (idempotent), kalıcı silme, moderasyon kancası — [ADR-0006](../adr/0006-depolama.md).
- **registry:** sync (liste hash'i → şema → sürüm + diff, kaldırılanlar silinmez), capability/kalite çıkarımı, kanonik eşleme, YAML override'ları, UI override'ları, lenient doğrulama, filtre/facet sorguları — [ADR-0003](../adr/0003-model-registry-ve-sema-versiyonlama.md).
- **providers/muapi:** katalog + **şema normalizasyonu** (canlı şeklin gerçek fixture'ıyla), submit (`?webhook=` yalnız query), poll, upload, estimate, balance, media silme, LLM/akış, ses uzantıları; 12 wiremock + 9 birim test.
- **providers/mock:** programlanabilir senaryolar, gömülü medya sunucusu, 16 modellik katalog.
- **costs:** maliyet kayıtları (yalnız-ekleme), bütçeler (`block|approve|warn`), onay eşiği, raporlar + CSV, org ayarları (rıza metinleri yer tutucu) — [ADR-0007](../adr/0007-maliyet-takibi-costs.md).
- **jobs:** Postgres kuyruğu (SKIP LOCKED, lease, dedupe), durum geçişleri, create (doğrulama, tahmin, bütçe/onay, idempotency), prepare/poll/mirror, webhook, iptal/onay/yeniden dene, **reconcile** (kendini onarma), periyodik görevler — [ADR-0004](../adr/0004-postgres-kuyrugu.md), [0005](../adr/0005-job-yasam-dongusu.md).
- **api:** kurulum/giriş/refresh rotasyonu/davet/API key, katalog + canlı fiyat, job'lar, asset'ler (imzalı içerik, Range), maliyet/bütçe/ayarlar, yönetim (sağlayıcı anahtarı, senkron, model ayarı, denetim), SSE (bilet + yeniden oynatma), webhook, sağlık, metrikler, SPA servisi — [ADR-0008](../adr/0008-kimlik-yetkilendirme.md), [0009](../adr/0009-sir-yonetimi.md), [0013](../adr/0013-gercek-zamanli-sse.md).
- **app:** roller (`api|worker|all|migrate|rotate-keys`), env yapılandırması, sağlayıcı kaydı, anahtar rotasyonu.
- **web:** kurulum/giriş/davet, Çalışma Alanı (legacy akışı: geçmiş + sonuç + komut alanı, şema formu, canlı fiyat, SSE), Katalog, Galeri, Maliyet, Yönetim; `schema-form` birim testleri.
- **Dağıtım:** Dockerfile, `docker-compose.yml` (postgres, minio, minio-init, migrate, api, worker), README, `docs/ops.md`.

## Kabul kriterleri ↔ test
| Kriter | Kanıt |
|---|---|
| Tüm katalog listelenir, kategori/kalite/fiyat filtreleri | `registry/tests/sync.rs`, `api::catalog_listing_filters_detail_and_estimate`; muapi fixture: 878/878 kayıt ayrıştırılır (`parse::parses_real_list_fixture_completely`) |
| Şemadan form + fiyat teklifi | `muapi::schema` (canlı şema fixture'ı geçerli JSON Schema'ya çevrilir), `web schema-form` testleri, `/estimate` |
| Üretim, webhook **ve** poller, aynalama | `jobs/tests/e2e.rs` (21 test: webhook ipucu, webhook enjeksiyonu, poller, çökme/reconcile, timeout, iptal…) |
| Maliyet kaydı, hata durumu | `provider_failure_marks_failed_with_zero_cost`, `actual_cost_differs_from_estimate`, `costs` testleri |
| Bütçe / onay eşiği | `budget_block_rejects_without_creating_a_job`, `approval_threshold_holds_job_until_approved`, API testleri |

## Kapı (faz bitiş kriteri)
`cargo fmt --check` ✔ · `cargo clippy --workspace --all-targets -- -D warnings` ✔ · `cargo test --workspace` (mock + wiremock, gerçek Postgres) ✔ · `npm test` + `npm run build` ✔ · `bash scripts/check-spdx.sh` ✔ · `docker compose config` ✔ (Faz 2 sonunda `up --build` ile doğrulandı) · gerçek binary ile uçtan uca duman testi (kurulum → senkron → job → aynalama) ✔.

## Yapılamayanlar / ertelenenler
- **OpenAPI üretimi (utoipa) yok;** web istemcisi el yazması (E-3). SPEC "OpenAPI'den tip güvenli client" der.
- `cargo deny` yerelde çalıştırılmadı (CI'da, E-2). `/history` ile belirsiz submit eşleştirme yok (A16).
- Moderasyon yalnızca kanca (`NoopGate`); Faz 3 kapsamıydı (S-A6).
- Prometheus metrikleri kaydediliyor ama `/metrics` yalnızca token ile korunabiliyor (varsayılan açık: ters proxy'de kapatın).
- Rate limit bellek içi / tek sunucu (ADR-0008).
- SPEC bölüm 13 yeni metni diskte yoktu (E-4); lisans/SPDX/CLA/cargo-deny kullanıcı özetine göre uygulandı.

## ⚠ Olay: istenmeden gerçek muapi'ye (herkese açık, anahtarsız) okuma istekleri
Duman testi sırasında `ayzek-app` **anahtar yokken** muapi sağlayıcısını kayıtlı tuttuğu için periyodik katalog senkronu çalıştı ve `api.muapi.ai`'ye **anahtarsız, yalnızca-okuma** istekleri attı (`GET /api/v1/models` ve model şemaları; bir kez, ~saniyeler içinde süreç öldürüldü). Hiçbir anahtar/proje verisi gönderilmedi, hiçbir üretim/harcama oluşmadı. Bu, "hiçbir harici sağlayıcıya gerçek istek yok" kuralının ihlalidir.
**Önlem (uygulandı):** `Provider::is_configured()` — anahtarsız sağlayıcıda katalog senkronu ve bakiye görevleri **hiç ağ isteği atmaz**; anahtar yalnızca yönetici panelden girilince (açık eylem) ilk senkron tetiklenir. Regresyon testi: `jobs::unconfigured_provider_never_touches_the_network` (wiremock `received_requests() == 0`).
Daha önce (planlama aşamasında, sizin bilginiz dahilinde) alınan herkese açık katalog/şema anlık görüntüleri fixture olarak kullanıldı.

## Canlıda test edilecekler
Bkz. [canli-dogrulanacaklar.md](canli-dogrulanacaklar.md) (A1–A17, C1–C3).
