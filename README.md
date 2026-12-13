# ayzek-studio

Sağlayıcı-bağımsız, avatar odaklı AI medya üretim platformu. **Rust** (axum, sqlx, tokio) + **React/TS** SPA.
Her kurulum **tek organizasyondur** (çok kiracılılık, kredi/cüzdan ve ödeme yoktur); sağlayıcıya yapılan harcama **USD olarak kaydedilir**, raporlanır, bütçe ve onay eşiğiyle sınırlanır.

> Lisans: [PolyForm Noncommercial 1.0.0](LICENSE) — ticari kullanım için lisans sahibiyle iletişime geçin. Katkı: [CONTRIBUTING.md](CONTRIBUTING.md), [CLA.md](CLA.md).

## Neler var (faz durumu: `docs/progress/`)
- **Katalog:** sağlayıcı modelleri API'den senkronize edilir (ilk sağlayıcı muapi.ai); şemadan **otomatik form**, canlı **fiyat teklifi**, kategori/kalite/fiyat filtreleri. Yeni model kod değişmeden panelde görünür.
- **Üretim:** iş kuyruğu (Postgres), webhook **ve** poller, çıktıların kendi depolamamıza (MinIO/S3) aynalanması, SSE ile canlı durum.
- **Maliyet:** gerçek harcama kaydı, günlük/haftalık/aylık bütçeler (`block|approve|warn`), onay eşiği, raporlar + CSV.
- **Roller:** ilk kurulumdaki kullanıcı **owner**; diğerleri **davetle** (açık kayıt yok).
- Sahne editörü, avatar, LLM yardımcıları ve ikinci sağlayıcı: sonraki fazlar — bkz. [docs/plan.md](docs/plan.md).

## Hızlı başlangıç (Docker Compose)
```bash
cp .env.example .env
# APP_MASTER_KEY=$(openssl rand -base64 32), HOOK_SECRET=$(openssl rand -hex 24), JWT_SECRET=$(openssl rand -hex 32) ve parolaları doldurun
docker compose up -d --build
# http://127.0.0.1:8080  → ilk açılışta "İlk Kurulum" ekranı (owner hesabı)
```
- Servisler: `postgres`, `migrate` (tek seferlik), `api`, `worker`; medya varsayılan olarak yerel `ayzekdata` volume'unda. MinIO/S3 isteğe bağlıdır (`--profile s3`, bkz. [ADR-0020](docs/adr/0020-varsayilan-depolama-yerel-volume.md)). Tek imaj/tek binary: `ayzek-app --role api|worker|all|migrate|rotate-keys`.
- **Sağlayıcı anahtarı:** *Yönetim → Sağlayıcılar* (ana anahtarla şifreli saklanır, geri gösterilmez). `MUAPI_API_KEY` env'i yedek yoldur.
- **Webhook:** `PUBLIC_BASE_URL` (dışarıdan erişilebilir adres) verirseniz sağlayıcıya `?webhook=` eklenir. **Boşsa** webhook gönderilmez ve sistem yalnızca poller ile çalışır.
- **TLS / ters proxy sizin sorumluluğunuzdadır.** API varsayılan olarak `127.0.0.1`'e bağlanır. Örnek Caddy: `ayzek.example.com { reverse_proxy 127.0.0.1:8080 }`. HTTPS'te `COOKIE_SECURE=true`.
- `ENABLE_MOCK_PROVIDER=true` sahte sağlayıcıyı açar (gerçek istek atmaz) — arayüzü denemek için.
- **`APP_MASTER_KEY`'i yedekleyin.** Kaybederseniz kayıtlı sağlayıcı anahtarlarını yeniden girmeniz gerekir. Rotasyon: `APP_MASTER_KEY_NEW` ile `--role rotate-keys`.

## Hazır imajla kurulum (GHCR, özel)
`main`'e her push, imajı `ghcr.io/<sahip>/ayzek-studio` olarak yayımlar (`latest`, kısa SHA, `v*` etiketleri). Paket özeldir; çekmek için `read:packages` yetkili bir token ile giriş yapın:
```bash
echo $GHCR_TOKEN | docker login ghcr.io -u <kullanici> --password-stdin
# .env içine:  AYZEK_IMAGE=ghcr.io/<sahip>/ayzek-studio:latest   AYZEK_PULL_POLICY=always
docker compose pull && docker compose up -d
```

## Geliştirme
```bash
# Postgres (yalnızca testler için), ffmpeg PATH'te olmalı
docker run -d --name ayzek-test-pg -e POSTGRES_USER=test -e POSTGRES_PASSWORD=test -e POSTGRES_DB=test -p 54329:5432 postgres:16-alpine
export TEST_DATABASE_URL=postgres://test:test@localhost:54329/test   # yoksa DB testleri atlanır

cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace            # providers/mock + wiremock; GERÇEK sağlayıcıya istek atılmaz
cd web && npm ci && npm test && npm run build
bash scripts/check-spdx.sh
```
Yerel çalıştırma: `DATABASE_URL=… APP_MASTER_KEY=… HOOK_SECRET=… JWT_SECRET=… ENABLE_MOCK_PROVIDER=true cargo run -p ayzek-app -- --role all` (web için `cd web && npm run dev`).

## Mimari
Kararlar `docs/adr/` (ADR-0000 kapsam kararları; ADR-0002 Provider soyutlaması; ADR-0003 şema normalizasyonu; ADR-0005 job yaşam döngüsü; ADR-0007 maliyet), veri modeli `docs/data-model.md`, legacy davranış sözleşmesi `docs/legacy-ux.md`, canlıda doğrulanacaklar `docs/progress/canli-dogrulanacaklar.md`.

```
crates/
  core/  media/  storage/  registry/  costs/  jobs/  api/  app/
  providers/{muapi,mock}/
web/     React SPA
config/  model-overrides/*.yml (kanonik eşleme/capability), ui-overrides/*.yml (form ipuçları)
```
