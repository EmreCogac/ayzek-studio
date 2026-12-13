# ADR-0001: Cargo workspace, crate sınırları ve bağımlılık yönü

- Durum: Kabul edildi (ADR-0000 ile revize) · Tarih: 2026-12-02

## Karar
```
core                 (domain tipleri, trait'ler, hata, USD tipi — başka crate'e bağımlı DEĞİL)
 ├─ media            (ffmpeg/ffprobe sarmalayıcıları; DB/S3'ten habersiz)
 ├─ storage          (object_store, mirror, SSRF, magic bytes)           → core, media
 ├─ registry         (katalog sync, şema normalizasyonu, kanonik eşleme, routing verisi) → core
 ├─ providers/{muapi,mock,fal} → core                                    (yalnızca Provider trait'i)
 ├─ costs            (maliyet kaydı, raporlar, bütçe/onay eşiği)         → core
 ├─ jobs             (kuyruk, worker, poller, webhook, flow motoru, router) → core, registry, storage, costs, media
 ├─ avatar  (Faz 3)  → core, jobs, registry, storage, media
 ├─ assist  (Faz 3 çekirdek, Faz 4 tam) → core, jobs, registry
 ├─ api              (axum, auth, DTO, OpenAPI)                          → hepsi
 └─ app              (main, config, migration, rol seçimi)               → api, jobs, providers/*
web/                 (React SPA)
```
Kurallar: (1) `core` hiçbir domain crate'ine bağlı değil; `providers/*` birbirine ve `jobs`'a bağlı değil. (2) Her domain crate kendi `sqlx` sorgularını taşır; **migration'lar `crates/app/migrations/` altında tek doğrusal dizi**. (3) **`sqlx` çalışma zamanı sorguları** kullanılır (`query`/`query_as` + `FromRow`), `query!` makroları ve `.sqlx` offline verisi **yok** (ADR-0019). (4) `unsafe_code = forbid`, `[workspace.lints]`, `fmt`+`clippy -D warnings`. (5) Her `.rs` dosyası SPDX başlığı taşır (ADR-0018).

Sapmalar (onaylı): probe/thumbnail/son kare `media`'da; `assist` crate'i eklendi; routing verisi `registry`'de, yürütmesi `jobs`'ta; `billing` yok, `costs` var.
