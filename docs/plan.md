# Faz Planı (Faz 1–4) — güncel (ADR-0000 sonrası)

Kararlar: tek organizasyon, `costs` crate'i (USD), ayrı repo, lisans PolyForm-NC, **gerçek sağlayıcıya istek yok**. Her faz çıkışında: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (mock/wiremock + test Postgres), `docker compose config`, web `npm run build`, SPDX kontrolü, `docs/progress/faz-N.md`.
Modül birleştirmesi: ilk planın dosya-başına ayrıntısı, kodun gerçek yerleşimiyle aşağıdaki "crate → modül" listesine indirgendi; atlananlar `docs/progress/faz-N.md` "yapılamayanlar"da.

## Faz 1 — Çekirdek
- `core`: ids, error, `Usd`, capability, canonical alanlar, `Provider` trait (+ `VoiceOps`/`LlmStream` uzantıları), job durum makinesi, `testkit`.
- `providers/mock`: programlanabilir senaryolar (gecikme, hata, `refunded`, dinamik fiyat, çift webhook).
- `providers/muapi`: istemci, katalog, şema normalizasyonu, submit/poll/upload/cost/balance/media, wiremock + fixture testleri.
- `registry`: sync (hash, versiyon, diff), capability/tier çıkarımı, kanonik eşleme (YAML override), sorgu/filtre.
- `media` (temel): probe, thumbnail, son kare, güvenli süreç çalıştırıcı. `storage`: object_store, magic, SSRF, mirror.
- `costs`: kayıt, bütçe, onay eşiği, rapor. `jobs`: kuyruk, worker, state, create/prepare_submit/poll/mirror, webhook, reconcile.
- `api`: auth (setup/login/refresh/davet/API key), kullanıcılar, modeller+estimate, jobs, assets, costs, admin (sync, model ayarı, key, bütçe, onay), SSE, hooks, healthz/readyz, metrics.
- `app`: roller, config, migration, telemetry, crypto. `web`: kurulum/giriş, çalışma alanı (şema form, fiyat, SSE), katalog, galeri, maliyet/yönetim.
- Deploy: Dockerfile, compose, README, CI. Lisans: LICENSE, CLA, CONTRIBUTING, deny.toml, SPDX denetimi.
**Kabul:** tüm katalog listelenir/filtrelenir; şemadan form+tahmin; mock ile üretim → webhook **ve** poller → aynalama → maliyet kaydı; bütçe/onay eşiği çalışır; hata durumu.

## Faz 2 — Sahne editörü
- `media`: offsets (saf), normalize, xfade/concat, ses miksi, overlay, render, progress; golden testler (lavfi).
- `jobs`: render handler, frame_extract; aksiyonlar: son kareden devam, iki kare arası, uzat (capability tabanlı model seçimi).
- `api`: edit projeleri CRUD/render/preview, aksiyon uçları. `web`: editör sayfası.
**Kabul:** 3 klip (farklı oran, biri sessiz) dissolve+slideleft render; süre = toplam − geçişler (±0.1 sn).

## Faz 3 — Avatar
- `assist` çekirdeği (tek LLM çağrısı), `VoiceOps` (mock+muapi), moderasyon kapısı (mock+muapi).
- `avatar`: domain, kalite kontrolleri (yerel; görüntü netlik/çözünürlük ve ses analizi; yüz algılama arayüzü + basit uygulama), rıza (yapılandırılabilir metin), kalıcı silme, flow'lar (character_sheet, candidates_from_text, lora_training, voice_clone, talking_video, scene_with_avatar, lipsync, dub), `script_chunker`.
- `jobs`: flow motoru. `api`/`web`: avatar kütüphanesi + sihirbaz, ses, konuşan video, rıza.
**Kabul:** foto/metin → karakter sayfası; ses seçimi + klon (onay durum makinesi); 90 sn script → parçalanıp tek video; avatar referanslı sahne; rıza + moderasyon.

## Faz 4 — LLM yardımcıları + fal.ai iskeleti + routing
- `assist`: prompt iyileştirici, reklam senaryosu, sosyal metin, `ContextProvider`, SSE stream.
- `providers/fal`: iskelet (queue API, şema normalizasyonu, wiremock testleri, ≥1 I2V modeli override).
- Routing: politika CRUD, `jobs::router` fallback, `job_attempts`. `web`: prompt iyileştirici, senaryo→editör, rota yönetimi.
**Kabul:** prompt iyileştirici + senaryo→editör; fal.ai I2V aynı akışta (wiremock); fallback testi.
