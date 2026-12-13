# ADR-0017: Dağıtım, migration ve repo yönetimi

- Durum: Kabul edildi (ADR-0000 ile revize) · Tarih: 2026-12-02

## Karar
- **Ayrı repo, temiz geçmiş.** Legacy repo dokunulmadan salt-okunur referans; `legacy/` taşıması iptal. Legacy davranış sözleşmesi `docs/legacy-ux.md`.
- Tek imaj/tek binary: `app --role api|worker|all|migrate|rotate-keys`. Compose: `postgres:16`, `minio` + `minio-init`, `migrate` (init), `api`, `worker`. API varsayılan `127.0.0.1`; TLS/ters proxy kurulumun işi (README örneği).
- Dockerfile çok aşamalı: web build → `cargo-chef` ile Rust build → `debian:bookworm-slim` + ffmpeg + non-root + `HEALTHCHECK /readyz`.
- Migration: gömülü `sqlx::migrate!`; `all` rolü başlangıçta `pg_advisory_lock` ile tek koşucu olarak çalıştırır; yalnızca ileri.
- İlk kurulum: `POST /api/auth/setup` (UI "Kurulum" ekranı).
- Yedek: `pg_dump` + bucket yedeği (`docs/ops.md`).
