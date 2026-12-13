# ADR-0006: Depolama — content-addressed

- Durum: Kabul edildi (ADR-0000 ile revize) · Tarih: 2026-12-02

## Karar
- Tek organizasyon olduğu için **tenant öneki yok**: anahtar `blobs/{sha256[0..2]}/{sha256}`; aynı baytlar organizasyon içinde tek blob (dedupe).
- `assets` satırı gerçektir; blob, hiçbir silinmemiş `assets` satırı ona referans vermeyince `purge` ile silinir. **"Kalıcı sil"** (avatar/ses) = ilgili asset'ler önce soft-delete, sonra aynı işlemde blob referansı kalmadıysa blob silinir; thumbnail/türevler de.
- Kütüphane: `object_store` (S3/MinIO + `LocalFileSystem` yerel/test). İmzalı URL: S3 için `Signer`; yerel backend'de uygulama kendi HMAC imzalı `/api/assets/{id}/content?exp=&sig=` uç noktasını sunar (geliştirme/test).
- Yükleme hattı: multipart → magic bytes (`infer`) → boyut/tür limiti → SHA-256 → store → `media::probe` → thumbnail → `assets` → moderasyon kancası.
- Aynalama: SSRF korumalı indirici (yalnızca http/https, çözümlenen IP public, yönlendirme adım adım doğrulanır, boyut/süre sınırı).
- `asset_provider_urls` cache'i (sağlayıcı URL'leri ≈1 saatte ölür); submit öncesi süresi yakınsa yeniden `upload`.
- Org ayarı `delete_provider_media`: aynalama sonrası `delete_media`.
